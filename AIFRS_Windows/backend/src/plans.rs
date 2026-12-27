//! Goal check-ins: a finished analysis saved as a plan, compared with what the
//! investments are worth later. It says where the plan stands, never what to do.

use crate::backtest::simulation::{PlanPaths, months_of};
use crate::db::{Db, Result};
use crate::pipeline::whatif::Analysis;
use crate::series::{day_number, from_day_number};
use jiff::ToSpan;
use jiff::civil::Date;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// How far the chance may move from where it started before the plan is no
/// longer "on track", in percentage points.
const ON_TRACK_POINTS: f64 = 5.0;
/// A check-in is due this long after the last one.
const REMIND_AFTER_MONTHS: i32 = 6;
const REMINDERS_OFF: &str = "plan_reminders_off";
const MOST_RUPEES: f64 = 1e11;

pub const RULE: &str = "On track: the chance of reaching the target, worked out from your latest value, is within 5 percentage points of the chance the plan started with. Ahead: more than 5 points above it. Behind: more than 5 points below it. All figures are before tax and costs.";

/// Everything a plan is measured with, copied when it was saved.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct PlanData {
    /// Day of the analysis, as days since 1970.
    start_day: i64,
    months: usize,
    capital: f64,
    monthly_sip: f64,
    step_up_pct: f64,
    target_inr: f64,
    start_chance: f64,
    seed: String,
    returns: Vec<f64>,
    ceiling_pct: f64,
    /// Poor, typical and good value at the end of each month.
    ranges: Vec<[f64; 3]>,
}

impl PlanData {
    fn paths(&self) -> PlanPaths<'_> {
        PlanPaths {
            history: &self.returns,
            ceiling_pct: self.ceiling_pct,
            monthly_sip: self.monthly_sip,
            step_up_pct: self.step_up_pct,
            seed_text: &self.seed,
        }
    }

    fn start(&self) -> Date {
        from_day_number(self.start_day)
    }

    fn after(&self, months: usize) -> Date {
        later(self.start(), i32::try_from(months).unwrap_or(i32::MAX))
    }

    fn goal_date(&self) -> Date {
        self.after(self.months)
    }
}

fn later(date: Date, months: i32) -> Date {
    date.saturating_add(months.months())
}

/// Whole months from `from` to `to`, none when `to` is earlier.
fn months_between(from: Date, to: Date) -> usize {
    let mut months = (i32::from(to.year()) - i32::from(from.year())) * 12
        + (i32::from(to.month()) - i32::from(from.month()));
    if later(from, months) > to {
        months -= 1;
    }
    usize::try_from(months).unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ahead,
    OnTrack,
    Behind,
    /// The goal date has passed and the value reaches the target.
    Met,
    NotMet,
}

/// The on-track rule.
pub fn standing(chance: f64, start_chance: f64) -> Status {
    // Chances are thousandths; the margin keeps exactly five points on track.
    let points = (chance - start_chance) * 100.0;
    if points < -ON_TRACK_POINTS - 1e-9 {
        Status::Behind
    } else if points > ON_TRACK_POINTS + 1e-9 {
        Status::Ahead
    } else {
        Status::OnTrack
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Values {
    pub date: Date,
    /// What the investments are worth on that day.
    pub value: f64,
    /// Everything put in up to that day.
    pub invested: f64,
}

#[derive(Debug, Serialize)]
pub struct Entry {
    pub id: i64,
    #[serde(flatten)]
    pub values: Values,
}

#[derive(Debug, Serialize)]
pub struct Point {
    pub date: Date,
    pub poor: f64,
    pub typical: f64,
    pub good: f64,
}

#[derive(Debug, Serialize)]
pub struct Standing {
    pub status: Status,
    /// From the latest value; none once the goal date has passed.
    pub chance: Option<f64>,
    pub years_left: f64,
    pub as_of: Date,
}

#[derive(Debug, Serialize)]
pub struct Plan {
    pub id: String,
    pub name: String,
    pub start: Date,
    pub goal_date: Date,
    pub target_inr: f64,
    pub start_chance: f64,
    pub monthly_sip: f64,
    pub step_up_pct: f64,
    pub range: Vec<Point>,
    pub entries: Vec<Entry>,
    /// None until a value has been entered.
    pub standing: Option<Standing>,
    pub rule: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub start: Date,
    pub goal_date: Date,
    pub last_entry: Option<Date>,
    /// A check-in is due and reminders are on.
    pub due: bool,
}

/// Why something could not be done, in words for the person.
pub type Refused = &'static str;

fn name_of(name: &str) -> std::result::Result<&str, Refused> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        Err("Give the plan a name of up to 80 characters.")
    } else {
        Ok(name)
    }
}

/// The plan to store for a finished analysis made on `made`.
pub fn plan_of(analysis: &Analysis<'_>, made: Date) -> std::result::Result<String, Refused> {
    let outcome = analysis.backtest.goal_outcome.as_ref();
    let (target, chance, horizon) = outcome
        .and_then(|o| Some((o.target_inr?, o.probability_of_target?, o.horizon_years)))
        .ok_or("A plan needs a target and an amount invested. Run an analysis with both.")?;
    let (returns, ceiling_pct, seed) = analysis.basis();
    let mut data = PlanData {
        start_day: day_number(made),
        months: months_of(horizon),
        capital: analysis.prefs.capital.unwrap_or(0.0).max(0.0),
        monthly_sip: analysis.prefs.monthly_sip.unwrap_or(0.0).max(0.0),
        step_up_pct: analysis.prefs.step_up_pct.unwrap_or(0.0).max(0.0),
        target_inr: target,
        start_chance: chance,
        seed,
        returns,
        ceiling_pct,
        ranges: Vec::new(),
    };
    data.ranges = data
        .paths()
        .ranges(data.capital, data.months)
        .ok_or("This analysis has too little price history for a plan.")?;
    serde_json::to_string(&data).map_err(|_| "The plan could not be saved.")
}

/// Where the plan stands after the latest of its entries.
fn standing_of(data: &PlanData, latest: &Values) -> Option<Standing> {
    let elapsed = months_between(data.start(), latest.date).min(data.months);
    let left = data.months - elapsed;
    let (status, chance) = if left == 0 || latest.date >= data.goal_date() {
        let met = latest.value >= data.target_inr;
        (if met { Status::Met } else { Status::NotMet }, None)
    } else {
        let chance = data
            .paths()
            .chance(latest.value, elapsed, left, data.target_inr)?;
        (standing(chance, data.start_chance), Some(chance))
    };
    Some(Standing {
        status,
        chance,
        years_left: if chance.is_some() {
            left as f64 / 12.0
        } else {
            0.0
        },
        as_of: latest.date,
    })
}

fn due(data: &PlanData, last_entry: Option<Date>, today: Date) -> bool {
    let last = last_entry.unwrap_or_else(|| data.start());
    today < data.goal_date() && today >= later(last, REMIND_AFTER_MONTHS)
}

fn read(data: &str) -> Option<PlanData> {
    serde_json::from_str(data).ok()
}

impl Db {
    pub fn add_plan(&self, id: &str, user: &str, name: &str, data: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO plans (id, user_id, name, data) VALUES (?1, ?2, ?3, ?4)",
            params![id, user, name, data],
        )?;
        Ok(())
    }

    /// False when this person has no such plan.
    pub fn delete_plan(&self, id: &str, user: &str) -> Result<bool> {
        Ok(self.lock().execute(
            "DELETE FROM plans WHERE id = ?1 AND user_id = ?2",
            [id, user],
        )? == 1)
    }

    pub fn plans(&self, user: &str, today: Date) -> Result<Vec<Listed>> {
        let reminders = self.reminders()?;
        let connection = self.lock();
        let mut query = connection.prepare(
            "SELECT id, name, data, (SELECT max(day) FROM plan_entries WHERE plan_id = plans.id)
             FROM plans WHERE user_id = ?1 ORDER BY rowid DESC",
        )?;
        let rows = query.query_map([user], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })?;
        let mut listed = Vec::new();
        for row in rows {
            let (id, name, data, last) = row?;
            if let Some(data) = read(&data) {
                let last_entry = last.map(from_day_number);
                listed.push(Listed {
                    id,
                    name,
                    start: data.start(),
                    goal_date: data.goal_date(),
                    due: reminders && due(&data, last_entry, today),
                    last_entry,
                });
            }
        }
        Ok(listed)
    }

    fn plan_data(&self, id: &str, user: &str) -> Result<Option<(String, PlanData)>> {
        let found: Option<(String, String)> = self
            .lock()
            .query_row(
                "SELECT name, data FROM plans WHERE id = ?1 AND user_id = ?2",
                [id, user],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(found.and_then(|(name, data)| Some((name, read(&data)?))))
    }

    /// Oldest first; entries of one day in the order they were made.
    fn entries(&self, plan: &str) -> Result<Vec<Entry>> {
        let connection = self.lock();
        let mut query = connection.prepare(
            "SELECT id, day, value, invested FROM plan_entries WHERE plan_id = ?1 ORDER BY day, id",
        )?;
        let rows = query.query_map([plan], |r| {
            Ok(Entry {
                id: r.get(0)?,
                values: Values {
                    date: from_day_number(r.get(1)?),
                    value: r.get(2)?,
                    invested: r.get(3)?,
                },
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// The whole plan. CPU-bound.
    pub fn plan(&self, id: &str, user: &str) -> Result<Option<Plan>> {
        let Some((name, data)) = self.plan_data(id, user)? else {
            return Ok(None);
        };
        let entries = self.entries(id)?;
        let standing = entries.last().and_then(|e| standing_of(&data, &e.values));
        let range = data
            .ranges
            .iter()
            .enumerate()
            .map(|(month, &[poor, typical, good])| Point {
                date: data.after(month + 1),
                poor,
                typical,
                good,
            })
            .collect();
        Ok(Some(Plan {
            id: id.into(),
            name,
            start: data.start(),
            goal_date: data.goal_date(),
            target_inr: data.target_inr,
            start_chance: data.start_chance,
            monthly_sip: data.monthly_sip,
            step_up_pct: data.step_up_pct,
            range,
            entries,
            standing,
            rule: RULE,
        }))
    }

    /// Adds an entry, or corrects the one named. None when there is no such plan
    /// or entry.
    pub fn put_entry(
        &self,
        plan: &str,
        user: &str,
        entry: Option<i64>,
        values: &Values,
        today: Date,
    ) -> Result<Option<std::result::Result<(), Refused>>> {
        let Some((_, data)) = self.plan_data(plan, user)? else {
            return Ok(None);
        };
        if values.date < data.start() || values.date > today {
            return Ok(Some(Err(
                "The date must be between the day of the analysis and today.",
            )));
        }
        let rupees = |v: f64| (0.0..=MOST_RUPEES).contains(&v);
        if !rupees(values.value) || !rupees(values.invested) {
            return Ok(Some(Err("Enter amounts in rupees, zero or more.")));
        }
        let day = day_number(values.date);
        let connection = self.lock();
        let changed = match entry {
            None => connection.execute(
                "INSERT INTO plan_entries (plan_id, day, value, invested) VALUES (?1, ?2, ?3, ?4)",
                params![plan, day, values.value, values.invested],
            )?,
            Some(id) => connection.execute(
                "UPDATE plan_entries SET day = ?3, value = ?4, invested = ?5
                 WHERE id = ?2 AND plan_id = ?1",
                params![plan, id, day, values.value, values.invested],
            )?,
        };
        Ok((changed == 1).then_some(Ok(())))
    }

    pub fn delete_entry(&self, plan: &str, user: &str, entry: i64) -> Result<bool> {
        Ok(self.lock().execute(
            "DELETE FROM plan_entries WHERE id = ?3 AND plan_id =
                 (SELECT id FROM plans WHERE id = ?1 AND user_id = ?2)",
            params![plan, user, entry],
        )? == 1)
    }

    pub fn reminders(&self) -> Result<bool> {
        Ok(self.setting(REMINDERS_OFF)?.is_none_or(|v| v != [1]))
    }

    pub fn set_reminders(&self, on: bool) -> Result<()> {
        self.set_setting(REMINDERS_OFF, &[u8::from(!on)])
    }
}

/// Saves a finished analysis as a plan and gives its identifier.
pub fn save(
    db: &Db,
    user: &str,
    name: &str,
    analysis: &Analysis<'_>,
    made: Date,
) -> std::result::Result<String, Option<Refused>> {
    let name = name_of(name)?;
    let data = plan_of(analysis, made)?;
    let id = uuid::Uuid::new_v4().to_string();
    db.add_plan(&id, user, name, &data).map_err(|error| {
        eprintln!("plans: {error}");
        None
    })?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn data() -> PlanData {
        let mut data = PlanData {
            start_day: day_number(date(2026, 1, 31)),
            months: 24,
            capital: 100_000.0,
            monthly_sip: 1_000.0,
            step_up_pct: 10.0,
            target_inr: 140_000.0,
            start_chance: 0.0,
            seed: "plan".into(),
            returns: (0..48)
                .map(|i| if i % 3 == 0 { -0.03 } else { 0.025 })
                .collect(),
            ceiling_pct: 30.0,
            ranges: Vec::new(),
        };
        data.ranges = data.paths().ranges(data.capital, data.months).unwrap();
        data.start_chance = data
            .paths()
            .chance(data.capital, 0, data.months, data.target_inr)
            .unwrap();
        data
    }

    fn entry(date: Date, value: f64) -> Values {
        Values {
            date,
            value,
            invested: 100_000.0,
        }
    }

    #[test]
    fn each_side_of_the_on_track_rule() {
        assert_eq!(standing(0.65, 0.70), Status::OnTrack);
        assert_eq!(standing(0.649, 0.70), Status::Behind);
        assert_eq!(standing(0.75, 0.70), Status::OnTrack);
        assert_eq!(standing(0.751, 0.70), Status::Ahead);
        assert_eq!(standing(0.70, 0.70), Status::OnTrack);
        assert_eq!(standing(0.0, 0.05), Status::OnTrack);
    }

    #[test]
    fn months_are_counted_whole() {
        let from = date(2026, 1, 31);
        for (to, months) in [
            (date(2025, 12, 1), 0),
            (date(2026, 1, 31), 0),
            (date(2026, 2, 27), 0),
            // The end of a shorter month completes it.
            (date(2026, 2, 28), 1),
            (date(2026, 3, 30), 1),
            (date(2026, 3, 31), 2),
            (date(2028, 1, 31), 24),
        ] {
            assert_eq!(months_between(from, to), months, "{to}");
        }
    }

    #[test]
    fn a_value_today_is_judged_over_the_months_left() {
        let data = data();
        assert_eq!(data.goal_date(), date(2028, 1, 31));
        assert!(0.0 < data.start_chance && data.start_chance < 1.0);
        let at = |day, value| standing_of(&data, &entry(day, value)).unwrap();
        let start = at(date(2026, 1, 31), 100_000.0);
        assert_eq!(start.status, Status::OnTrack);
        assert_eq!(start.chance, Some(data.start_chance));
        assert_eq!(start.years_left, 2.0);
        let low = at(date(2027, 1, 31), 50_000.0);
        assert_eq!((low.status, low.years_left), (Status::Behind, 1.0));
        let high = at(date(2027, 1, 31), 200_000.0);
        assert_eq!((high.status, high.chance), (Status::Ahead, Some(1.0)));
        for day in [date(2028, 1, 31), date(2030, 6, 1)] {
            let met = at(day, 140_000.0);
            assert_eq!(
                (met.status, met.chance, met.years_left),
                (Status::Met, None, 0.0)
            );
            assert_eq!(at(day, 139_999.0).status, Status::NotMet);
        }
    }

    #[test]
    fn the_expected_range_is_ordered_and_grows_by_the_instalments() {
        let data = data();
        assert_eq!(data.ranges.len(), 24);
        assert!(data.ranges.iter().all(|[p, t, g]| p <= t && t <= g));
        // Instalments of the second year are a tenth larger.
        let flat = PlanData {
            returns: vec![0.0; 24],
            ..data
        };
        let ranges = flat.paths().ranges(0.0, 24).unwrap();
        assert_eq!(ranges[11][1], 12_000.0);
        assert_eq!(ranges[23][1], 25_200.0);
        // From a year in, only the larger instalments are still to come.
        assert_eq!(flat.paths().chance(0.0, 12, 12, 13_200.0), Some(1.0));
        assert_eq!(flat.paths().chance(0.0, 12, 12, 13_201.0), Some(0.0));
    }

    #[test]
    fn a_check_in_is_due_six_months_after_the_last() {
        let data = data();
        assert!(!due(&data, None, date(2026, 7, 30)));
        assert!(due(&data, None, date(2026, 7, 31)));
        assert!(!due(&data, Some(date(2026, 7, 31)), date(2027, 1, 30)));
        assert!(due(&data, Some(date(2026, 7, 31)), date(2027, 1, 31)));
        // Nothing to check once the goal date has come.
        assert!(!due(&data, None, data.goal_date()));
    }

    #[test]
    fn an_existing_database_gains_the_plan_tables_and_keeps_its_data() {
        let folder = std::env::temp_dir().join(format!("aifrs-upgrade-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("aifrs.sqlite");
        {
            let old = Db::open(&path).unwrap();
            old.lock()
                .execute_batch(
                    "DROP TABLE plan_entries; DROP TABLE plans;
                     INSERT INTO settings (name, value) VALUES ('kept', x'01');",
                )
                .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.setting("kept").unwrap(), Some(vec![1]));
        db.add_plan("p", "u", "Home", "{}").unwrap();
        // Unreadable data is not shown, and does not break the list.
        assert!(db.plans("u", date(2026, 1, 1)).unwrap().is_empty());
        assert!(db.plan("p", "u").unwrap().is_none());
        drop(db);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
