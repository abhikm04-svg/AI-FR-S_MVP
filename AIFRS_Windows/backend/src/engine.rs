//! One analysis from start to finish: researcher, analyst, backtester, reporter.

use crate::analysis::goals::resolve_goal;
use crate::analysis::scoring::{is_investable_fund, no_match_message};
use crate::analysis::selection;
use crate::backtest::portfolio::Prices;
use crate::db::Db;
use crate::holdings::Holdings;
use crate::llm::Provider;
use crate::market::{FUNDS, Market, STOCKS};
use crate::model::{AfterInflation, BacktestSummary};
use crate::model::{AssetMetrics, AssetRef, UserPrefs};
use crate::pipeline::{analyst, backtester, researcher};
use crate::rates::{self, Kind, Rates};
use crate::report;
use crate::sessions::RunState;
use crate::settings::Settings;
use jiff::civil::Date;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, RwLock};
use tokio::task::{JoinError, JoinSet, spawn_blocking};
use tokio::time::Instant;

const RUN_TIMEOUT: Duration = Duration::from_secs(900);
const FUNDAMENTALS_CONCURRENCY: usize = 8;
/// Runs whose prices are kept for the result screen's chart.
const CACHED_RUNS: usize = 4;
/// The share of the time left that a model may use.
const MODEL_SHARE: f64 = 0.9;
const UNEXPECTED: &str = "The analysis failed unexpectedly. Please try again.";
const TOO_LONG: &str = "The analysis took too long and was stopped. Please try again.";
const STOPPED: &str = "You stopped this analysis.";

/// Read-held while a run has a calculation on another thread.
type Busy = Arc<RwLock<()>>;

/// Runs a calculation on its own thread, marking the run as busy until it ends,
/// whether or not anyone is still waiting for it.
async fn apart<T: Send + 'static>(
    busy: &Busy,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, JoinError> {
    let held = busy.clone().read_owned().await;
    spawn_blocking(move || {
        let _held = held;
        work()
    })
    .await
}

pub struct Engine {
    pub db: Arc<Db>,
    pub market: Market,
    pub settings: Arc<Settings>,
    pub holdings: Holdings,
    /// Price series by session, never stored.
    prices: Mutex<Vec<(String, Arc<Prices>)>>,
    /// How long one analysis may take, in milliseconds.
    run_limit: AtomicU64,
}

/// A failure with its message for the person.
struct Stop(String);

impl<E: std::error::Error> From<E> for Stop {
    fn from(error: E) -> Self {
        // Source errors are written for the person; anything else is not.
        eprintln!("run: {error}");
        Stop(UNEXPECTED.into())
    }
}

fn source(error: crate::sources::SourceError) -> Stop {
    Stop(error.0)
}

fn settings_failed(error: crate::settings::SettingsError) -> Stop {
    eprintln!("run: {error}");
    Stop(UNEXPECTED.into())
}

fn with_facts(mut m: AssetMetrics, facts: &BTreeMap<&str, String>) -> AssetMetrics {
    let take = |key: &str, slot: &mut String| {
        if let Some(value) = facts.get(key) {
            slot.clone_from(value);
        }
    };
    take("market_cap_cr", &mut m.market_cap_cr);
    take("pe_ratio", &mut m.pe_ratio);
    take("pb_ratio", &mut m.pb_ratio);
    take("debt_to_equity", &mut m.debt_to_equity);
    take("roe", &mut m.roe);
    take("eps_ttm", &mut m.eps_ttm);
    take("dividend_yield", &mut m.dividend_yield);
    take("expense_ratio", &mut m.expense_ratio);
    m
}

impl Engine {
    pub fn new(db: Arc<Db>, market: Market, settings: Arc<Settings>) -> Self {
        let holdings = Holdings::new(db.clone(), market.endpoints.clone());
        Self {
            holdings,
            db,
            market,
            settings,
            prices: Mutex::default(),
            run_limit: AtomicU64::new(RUN_TIMEOUT.as_millis() as u64),
        }
    }

    /// Shortens the time an analysis may take (tests).
    pub fn set_run_limit(&self, limit: Duration) {
        self.run_limit
            .store(limit.as_millis() as u64, Ordering::Relaxed);
    }

    pub fn cached_prices(&self, session: &str) -> Option<Arc<Prices>> {
        let cache = self.prices.lock().unwrap_or_else(|p| p.into_inner());
        cache.iter().find(|c| c.0 == session).map(|c| c.1.clone())
    }

    fn keep_prices(&self, session: &str, prices: Arc<Prices>) {
        let mut cache = self.prices.lock().unwrap_or_else(|p| p.into_inner());
        cache.push((session.to_string(), prices));
        if cache.len() > CACHED_RUNS {
            cache.remove(0);
        }
    }

    /// Runs a claimed session to its end and records how it went.
    pub async fn run(self: Arc<Self>, session: String, prefs: UserPrefs, stop: Arc<Notify>) {
        let engine = self.clone();
        let id = session.clone();
        let limit = Duration::from_millis(self.run_limit.load(Ordering::Relaxed));
        let deadline = Instant::now() + limit;
        // Its own task, so that a panic ends this run and not the program.
        let busy = Busy::default();
        let held = busy.clone();
        let mut task =
            tokio::spawn(async move { engine.pipeline(&id, &prefs, deadline, &held).await });
        let error = tokio::select! {
            ended = tokio::time::timeout(limit, &mut task) => match ended {
                Ok(Ok(Ok(()))) => None,
                Ok(Ok(Err(Stop(message)))) => Some(message),
                Ok(Err(_)) => Some(UNEXPECTED.to_string()),
                Err(_) => {
                    task.abort();
                    Some(TOO_LONG.to_string())
                }
            },
            () = stop.notified() => {
                task.abort();
                // Waited for, so that nothing more is saved after the run is recorded as stopped.
                match task.await {
                    Ok(Ok(())) => None,
                    _ => Some(STOPPED.to_string()),
                }
            }
        };
        // Aborting a run does not stop a calculation already on its own thread. The run
        // is not over, and keeps its place among those running, until that has ended.
        drop(busy.write().await);
        if let Err(e) = self.db.end_session(&session, error.as_deref()) {
            eprintln!("run: {e}");
        }
    }

    async fn pipeline(
        &self,
        session: &str,
        prefs: &UserPrefs,
        deadline: Instant,
        busy: &Busy,
    ) -> Result<(), Stop> {
        let today = crate::series::today_local();
        let mut state = RunState {
            node_status: "researching".into(),
            ..RunState::default()
        };
        self.db.save_state(session, &state)?;

        let (universe, prices, metrics, warnings) = self.research(prefs, today, busy).await?;
        state.node_status = "analyzing".into();
        state.analyzed_metrics = metrics;
        // The universe's metrics are too many to store at every step.
        let scanned = std::mem::take(&mut state.analyzed_metrics);
        self.db.save_state(session, &state)?;

        let screen = analyst::screen(&scanned, prefs, &warnings);
        state.goal_assessment = Some(screen.assessment.clone());
        if screen.eligible.is_empty() {
            state.node_status = "error".into();
            self.db.save_state(session, &state)?;
            return Err(Stop(no_match_message(&screen.assessment)));
        }
        state.analyzed_metrics = self
            .with_fundamentals(analyst::shortlist(
                &screen.eligible,
                selection::risk_level(prefs).is_some(),
            ))
            .await?;
        state.node_status = "backtesting".into();
        self.db.save_state(session, &state)?;

        let benchmarks = self.market.benchmarks(today).await;
        let prices = Arc::new(prices);
        self.keep_prices(session, prices.clone());
        crate::rates::refresh(&self.db, &self.market.endpoints, today).await;
        let rates = crate::rates::current(&self.db, today);
        let shortlist = state.analyzed_metrics.clone();
        let (assessment, owned_prefs, seed) =
            (screen.assessment, prefs.clone(), session.to_string());
        let used = rates.clone();
        let outcome = apart(busy, move || {
            backtester::analyse(&backtester::Inputs {
                shortlist: &shortlist,
                assessment: &assessment,
                prefs: &owned_prefs,
                seed: &seed,
                prices: &prices,
                downloaded: &benchmarks,
                universe: &universe,
                rates: Some(&used),
            })
        })
        .await?;
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(error) => {
                state.node_status = "error".into();
                self.db.save_state(session, &state)?;
                return Err(Stop(error.0));
            }
        };
        state.analyzed_metrics = outcome.shortlist;
        state.goal_assessment = Some(outcome.assessment);
        state.portfolio = outcome.positions;
        let outcome_summary = outcome.summary;
        state.what_if = Some(outcome.saved);
        state.scenarios = outcome.scenarios;
        state.after_inflation = after_inflation(&outcome_summary, &rates);
        state.backtest = Some(outcome_summary);
        state.rates = Some(rates);
        state.overlap = self.holdings.overlap(&state.portfolio, today).await;
        state.node_status = "reporting".into();
        self.db.save_state(session, &state)?;

        let (thesis, by) = self.write_report(&state, prefs, today, deadline).await?;
        state.final_thesis = thesis;
        state.report_source = by;
        state.node_status = "done".into();
        Ok(self.db.save_state(session, &state)?)
    }

    async fn research(
        &self,
        prefs: &UserPrefs,
        today: Date,
        busy: &Busy,
    ) -> Result<(Vec<AssetRef>, Prices, Vec<AssetMetrics>, Vec<String>), Stop> {
        let mut warnings = Vec::new();
        if prefs.instruments.iter().any(|i| i == FUNDS) && self.db.active_schemes()?.is_empty() {
            warnings.push(
                "Mutual-fund prices have not been downloaded yet, so only exchange-traded funds \
                 were considered. The download runs in the background; try again when it has \
                 finished."
                    .to_string(),
            );
        }
        let found = self
            .market
            .universe(&prefs.instruments, today)
            .await
            .map_err(source)?;
        warnings.extend(found.warnings);
        let horizon = resolve_goal(prefs).horizon_years;
        let universe: Vec<AssetRef> = found
            .assets
            .into_iter()
            .filter(|a| {
                a.instrument_type == STOCKS
                    || is_investable_fund(&a.name, a.category.as_deref(), horizon)
            })
            .collect();
        if universe.is_empty() {
            return Err(Stop(
                "No candidate assets were found for the selected instruments.".into(),
            ));
        }
        let tickers: Vec<String> = universe.iter().map(|a| a.ticker.clone()).collect();
        let prices: Prices = self
            .market
            .prices(&tickers, today)
            .await
            .map_err(source)?
            .into_iter()
            .collect();
        if prices.is_empty() {
            return Err(Stop(
                "No price history could be loaded for the selected instruments.".into(),
            ));
        }
        let missing = tickers.iter().filter(|t| !prices.contains_key(*t)).count();
        if missing > 0 {
            warnings.push(format!(
                "Price history could not be loaded for {missing} of {} instruments, so they \
                 were not screened.",
                tickers.len()
            ));
        }
        let (universe, prices, metrics) = apart(busy, move || {
            let metrics =
                researcher::universe_metrics(&universe, &prices, &crate::rates::safe_rate());
            (universe, prices, metrics)
        })
        .await?;
        Ok((universe, prices, metrics, warnings))
    }

    async fn with_fundamentals(&self, picks: Vec<AssetMetrics>) -> Result<Vec<AssetMetrics>, Stop> {
        let mut facts = HashMap::new();
        let mut waiting = picks.iter().map(|m| m.ticker.clone());
        let mut running = JoinSet::new();
        loop {
            while running.len() < FUNDAMENTALS_CONCURRENCY {
                let Some(ticker) = waiting.next() else { break };
                let lookup = self.market.fundamentals_task(ticker.clone());
                running.spawn(async move { (ticker, lookup.await) });
            }
            let Some(done) = running.join_next().await else {
                break;
            };
            let (ticker, found) = done?;
            facts.insert(ticker, found);
        }
        Ok(picks
            .into_iter()
            .map(|m| match facts.get(&m.ticker) {
                Some(found) => with_facts(m, found),
                None => m,
            })
            .collect())
    }

    /// The report with its disclaimer, and who wrote it.
    async fn write_report(
        &self,
        state: &RunState,
        prefs: &UserPrefs,
        today: Date,
        deadline: Instant,
    ) -> Result<(String, String), Stop> {
        let (Some(assessment), Some(backtest)) = (&state.goal_assessment, &state.backtest) else {
            return Err(Stop(UNEXPECTED.into()));
        };
        let facts = report::Facts {
            metrics: &state.analyzed_metrics,
            prefs,
            assessment,
            portfolio: &state.portfolio,
            backtest,
            rates: state.rates.as_ref(),
            after_inflation: state.after_inflation.as_ref(),
            date: today,
        };
        let plain = |notice: &str| Ok((report::plain(&facts, notice), String::new()));
        let Some(provider) = self.settings.provider().map_err(settings_failed)? else {
            return plain(
                "No AI provider is connected, so this report restates the analysis figures \
                 without commentary.",
            );
        };
        if !self
            .settings
            .describe(provider)
            .map_err(settings_failed)?
            .ready
        {
            return plain(&format!(
                "{} is chosen but not set up, so this report restates the analysis figures \
                 without commentary.",
                provider.name()
            ));
        }
        // Some of the time left is kept for writing the plain report instead.
        let wait = deadline
            .saturating_duration_since(Instant::now())
            .mul_f64(MODEL_SHARE);
        let prompt = report::prompt(&facts);
        let Ok(answer) = tokio::time::timeout(wait, self.ask(provider, &prompt)).await else {
            return plain(&format!(
                "The AI-written commentary was unavailable (the {} service did not answer in \
                 time), so this report restates the analysis figures without interpretation.",
                provider.name()
            ));
        };
        match answer? {
            Ok((text, model)) => {
                // A disclaimer of the model's own is replaced, so it is not judged.
                if report::advice_wording(&report::without_disclaimer(&text)).is_some() {
                    return plain(
                        "The AI-written commentary read as advice, which this app does not give, \
                         so this report restates the analysis figures instead.",
                    );
                }
                Ok((
                    report::with_disclaimer(&text),
                    format!("{} {model}", provider.name()),
                ))
            }
            Err(reason) => plain(&format!(
                "The AI-written commentary was unavailable ({reason}), so this report restates \
                 the analysis figures without interpretation."
            )),
        }
    }

    /// The chosen provider's answer to `prompt`, cleared of advice and carrying
    /// the disclaimer, with the model's name; or why there is none.
    pub async fn comment(&self, prompt: &str) -> Result<(String, String), String> {
        let failed = |_| "The AI settings could not be read.".to_string();
        let provider = self
            .settings
            .provider()
            .map_err(failed)?
            .filter(|p| self.settings.describe(*p).is_ok_and(|d| d.ready))
            .ok_or("Connect an AI provider in Settings first.")?;
        let (text, model) = self
            .ask(provider, prompt)
            .await
            .map_err(|stop| stop.0)?
            .map_err(|reason| format!("The AI provider did not answer: {reason}."))?;
        if report::advice_wording(&report::without_disclaimer(&text)).is_some() {
            return Err(
                "The AI's answer read as advice, which this app does not give, so it \
                        was discarded."
                    .into(),
            );
        }
        Ok((
            report::with_disclaimer(&text),
            format!("{} {model}", provider.name()),
        ))
    }

    /// The model's text and name, or why there is none.
    async fn ask(
        &self,
        provider: Provider,
        prompt: &str,
    ) -> Result<Result<(String, String), String>, Stop> {
        let llm = self.settings.llm(provider).map_err(settings_failed)?;
        let mut model = self.settings.model(provider).map_err(settings_failed)?;
        if model.is_empty() {
            model = llm.automatic_model().await.unwrap_or_default();
        }
        Ok(match llm.generate(&model, prompt).await {
            Ok(text) => Ok((text, model)),
            Err(error) => Err(error.reason(provider)),
        })
    }
}

/// The backtest's yearly returns with inflation over its own years taken out.
fn after_inflation(summary: &BacktestSummary, rates: &Rates) -> Option<AfterInflation> {
    let (from, to) = (summary.start.parse().ok()?, summary.end.parse().ok()?);
    let inflation = rates::inflation_between(from, to, rates.value(Kind::Inflation))?;
    let real = |pct: f64| rates::after_inflation_pct(pct, inflation);
    Some(AfterInflation {
        inflation_pct: inflation,
        portfolio_pct: real(summary.portfolio.cagr_pct),
        benchmark_pct: summary.benchmark.as_ref().map(|b| real(b.cagr_pct)),
    })
}

#[cfg(test)]
mod apart_tests {
    use super::*;

    #[tokio::test]
    async fn a_dropped_run_stays_busy_until_its_calculation_ends() {
        let busy = Busy::default();
        let (finish, wait) = std::sync::mpsc::channel::<()>();
        let (started, running) = tokio::sync::oneshot::channel::<()>();
        let held = busy.clone();
        let run = tokio::spawn(async move {
            apart(&held, move || {
                started.send(()).unwrap();
                wait.recv().unwrap();
            })
            .await
        });
        running.await.unwrap();
        run.abort();
        assert!(run.await.is_err(), "the run was dropped");
        assert!(busy.try_write().is_err(), "its calculation still runs");
        finish.send(()).unwrap();
        drop(busy.write().await);
    }
}
