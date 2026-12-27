//! The fund houses and where each publishes its monthly portfolio, for the
//! person to open in their own browser. The app never requests, checks or
//! preloads these addresses.

/// AMFI's terms allow a link to its home page only.
const AMFI: &str = "https://www.amfiindia.com/";
const LOOK_AT_AMFI: &str =
    "This house's page is not known. Open AMFI's home page and look for Portfolio Disclosure.";
const DOWNLOADED: &str = "The app downloads this house's files itself.";
const HOME_ONLY: &str = "This is the house's home page: look for its portfolio disclosures.";

#[derive(Debug)]
pub struct House {
    pub name: &'static str,
    /// What the house's scheme names start with, in lower case.
    pub starts: &'static [&'static str],
    pub url: &'static str,
    pub note: Option<&'static str>,
}

const fn page(name: &'static str, starts: &'static [&'static str], url: &'static str) -> House {
    House {
        name,
        starts,
        url,
        note: None,
    }
}

const fn home(name: &'static str, starts: &'static [&'static str], url: &'static str) -> House {
    House {
        name,
        starts,
        url,
        note: Some(HOME_ONLY),
    }
}

const fn unlisted(name: &'static str, starts: &'static [&'static str]) -> House {
    House {
        name,
        starts,
        url: AMFI,
        note: Some(LOOK_AT_AMFI),
    }
}

const fn downloaded(
    name: &'static str,
    starts: &'static [&'static str],
    url: &'static str,
) -> House {
    House {
        name,
        starts,
        url,
        note: Some(DOWNLOADED),
    }
}

const fn noted(
    name: &'static str,
    starts: &'static [&'static str],
    url: &'static str,
    note: &'static str,
) -> House {
    House {
        name,
        starts,
        url,
        note: Some(note),
    }
}

pub const HOUSES: [House; 56] = [
    home("360 ONE Mutual Fund", &["360 one "], "https://360.one/"),
    page(
        "Abakkus Mutual Fund",
        &["abakkus "],
        "https://www.abakkusmf.com/statutory-disclosures.html",
    ),
    page(
        "Aditya Birla Sun Life Mutual Fund",
        &["aditya birla sun life "],
        "https://mutualfund.adityabirlacapital.com/forms-and-downloads/portfolio",
    ),
    unlisted("AlphaGrep Mutual Fund", &["alphagrep "]),
    unlisted("Angel One Mutual Fund", &["angel one "]),
    page(
        "Axis Mutual Fund",
        &["axis "],
        "https://www.axismf.com/statutory-disclosures",
    ),
    unlisted("ASK Mutual Fund", &["ask "]),
    unlisted("Bajaj Finserv Mutual Fund", &["bajaj finserv "]),
    home(
        "Bandhan Mutual Fund",
        &["bandhan ", "idfc "],
        "https://bandhanmutual.com/",
    ),
    page(
        "Bank of India Mutual Fund",
        &["bank of india "],
        "https://www.boimf.in/investor-corner#t2",
    ),
    page(
        "Baroda BNP Paribas Mutual Fund",
        &["baroda bnp paribas "],
        "https://www.barodabnpparibasmf.in/downloads/monthly-portfolio-scheme",
    ),
    home(
        "Canara Robeco Mutual Fund",
        &["canara robeco "],
        "https://canararobeco.com/",
    ),
    page(
        "Capitalmind Mutual Fund",
        &["capitalmind "],
        "https://capitalmindmf.com/statutory-disclosures.html",
    ),
    page(
        "Carnelian Mutual Fund",
        &["carnelian "],
        "https://carnelianmf.com/statutory-disclosures",
    ),
    unlisted("Choice Mutual Fund", &["choice "]),
    page(
        "DSP Mutual Fund",
        &["dsp "],
        "https://www.dspim.com/mandatory-disclosures/portfolio-disclosures",
    ),
    home(
        "Edelweiss Mutual Fund",
        &["edelweiss ", "bharat bond "],
        "https://edelweissmf.com/",
    ),
    unlisted(
        "Franklin Templeton Mutual Fund",
        &["franklin ", "templeton "],
    ),
    page(
        "Groww Mutual Fund",
        &["groww "],
        "https://www.growwmf.in/statutory-disclosure/portfolio",
    ),
    page(
        "HDFC Mutual Fund",
        &["hdfc "],
        "https://www.hdfcfund.com/statutory-disclosure/portfolio/monthly-portfolio",
    ),
    home("Helios Mutual Fund", &["helios "], "https://heliosmf.in/"),
    home(
        "HSBC Mutual Fund",
        &["hsbc "],
        "https://www.assetmanagement.hsbc.co.in/",
    ),
    noted(
        "ICICI Prudential Mutual Fund",
        &["icici prudential ", "bharat 22 "],
        "https://www.icicipruamc.com/",
        "This is the house's home page: look for Downloads, then Disclosures, then Monthly portfolio.",
    ),
    unlisted("IL&FS Mutual Fund", &["il&fs "]),
    home(
        "Invesco Mutual Fund",
        &["invesco "],
        "https://invescomutualfund.com/",
    ),
    page(
        "ITI Mutual Fund",
        &["iti "],
        "https://www.itiamc.com/statuory-disclosure",
    ),
    home(
        "Jio BlackRock Mutual Fund",
        &["jioblackrock ", "jio blackrock "],
        "https://jioblackrockamc.com/",
    ),
    page(
        "JM Financial Mutual Fund",
        &["jm "],
        "https://www.jmfinancialmf.com/downloads/Portfolio-Disclosure",
    ),
    home(
        "Kotak Mahindra Mutual Fund",
        &["kotak "],
        "https://kotakmf.com/",
    ),
    unlisted("Lakshya Mutual Fund", &["lakshya "]),
    page(
        "LIC Mutual Fund",
        &["lic "],
        "https://www.licmf.com/sid-disclosure",
    ),
    home(
        "Mahindra Manulife Mutual Fund",
        &["mahindra manulife ", "mahindramanulife "],
        "https://mahindramanulife.com/",
    ),
    home(
        "Mirae Asset Mutual Fund",
        &["mirae asset "],
        "https://www.miraeassetmf.co.in/",
    ),
    unlisted("Monarch Mutual Fund", &["monarch "]),
    page(
        "Motilal Oswal Mutual Fund",
        &["motilal oswal "],
        "https://www.motilaloswalmf.com/downloads/scheme-portfolio-details",
    ),
    page(
        "Navi Mutual Fund",
        &["navi "],
        "https://navi.com/mutual-fund/downloads/portfolio",
    ),
    page(
        "Nippon India Mutual Fund",
        &["nippon india ", "reliance ", "cpse "],
        "https://mf.nipponindiaim.com/investor-service/downloads/factsheet-portfolio-and-other-disclosures",
    ),
    unlisted("NJ Mutual Fund", &["nj "]),
    page(
        "Old Bridge Mutual Fund",
        &["old bridge "],
        "https://oldbridgemf.com/statutory-disclosures.html",
    ),
    unlisted("PGIM India Mutual Fund", &["pgim india "]),
    downloaded(
        "PPFAS Mutual Fund",
        &["parag parikh "],
        "https://amc.ppfas.com/downloads/portfolio-disclosure/",
    ),
    page(
        "quant Mutual Fund",
        &["quant "],
        "https://quantmutual.com/statutory-disclosures",
    ),
    page(
        "Quantum Mutual Fund",
        &["quantum "],
        "https://www.quantumamc.com/portfolio/combined/-1/1/0/0",
    ),
    home("Samco Mutual Fund", &["samco "], "https://samcomf.com/"),
    page(
        "SBI Mutual Fund",
        &["sbi "],
        "https://www.sbimf.com/portfolios",
    ),
    unlisted("Shriram Mutual Fund", &["shriram "]),
    home(
        "Sundaram Mutual Fund",
        &["sundaram "],
        "https://www.sundarammutual.com/",
    ),
    downloaded(
        "Tata Mutual Fund",
        &["tata "],
        "https://www.tatamutualfund.com/schemes-related/portfolio",
    ),
    home(
        "Taurus Mutual Fund",
        &["taurus "],
        "https://taurusmutualfund.com/",
    ),
    unlisted("The Wealth Company Mutual Fund", &["the wealth company "]),
    unlisted("Trust Mutual Fund", &["trustmf ", "trust mf "]),
    page(
        "Unifi Mutual Fund",
        &["unifi "],
        "https://unifimf.com/statutorydocuments/",
    ),
    page(
        "Union Mutual Fund",
        &["union "],
        "https://www.unionmf.com/about-us/downloads/monthly-portfolio",
    ),
    page(
        "UTI Mutual Fund",
        &["uti "],
        "https://www.utimf.com/downloads/consolidate-all-portfolio-disclosure",
    ),
    unlisted("WhiteOak Capital Mutual Fund", &["whiteoak capital "]),
    noted(
        "Zerodha Mutual Fund",
        &["zerodha "],
        "https://www.zerodhafundhouse.com/resources/disclosures",
        "Look for the monthly portfolio on this page.",
    ),
];

/// The house whose scheme `name` is.
impl House {
    /// Whether the address is the house's own, not AMFI's for want of one.
    pub fn page_known(&self) -> bool {
        self.url != AMFI
    }
}

pub fn of(name: &str) -> Option<&'static House> {
    let name = name.to_lowercase();
    HOUSES
        .iter()
        .find(|h| h.starts.iter().any(|s| name.starts_with(s)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_link_is_https_and_no_house_is_listed_twice() {
        let mut names = std::collections::BTreeSet::new();
        let mut starts = std::collections::BTreeSet::new();
        for house in &HOUSES {
            assert!(house.url.starts_with("https://"), "{}", house.url);
            assert!(names.insert(house.name), "{}", house.name);
            for start in house.starts {
                assert!(starts.insert(*start), "{start}");
            }
            // AMFI's home page always comes with what to look for there.
            assert_eq!(house.url == AMFI, house.note == Some(LOOK_AT_AMFI));
        }
    }

    /// A scheme of every house, as named in AMFI's NAV file of 24 December 2026.
    #[test]
    fn scheme_names_find_their_house() {
        let listed = [
            ("360 ONE Flexicap Fund", "360 ONE Mutual Fund"),
            ("Abakkus Flexi Cap Fund", "Abakkus Mutual Fund"),
            (
                "Aditya Birla Sun Life Corporate Bond Fund",
                "Aditya Birla Sun Life Mutual Fund",
            ),
            ("AlphaGrep Flexi Cap Fund", "AlphaGrep Mutual Fund"),
            ("ANGEL ONE NIFTY 50 ETF", "Angel One Mutual Fund"),
            ("Axis Children's Fund", "Axis Mutual Fund"),
            ("Bajaj Finserv Flexi Cap Fund", "Bajaj Finserv Mutual Fund"),
            ("BANDHAN Corporate Bond Fund", "Bandhan Mutual Fund"),
            (
                "BANK OF INDIA CREDIT RISK FUND",
                "Bank of India Mutual Fund",
            ),
            (
                "Baroda BNP Paribas Dividend Yield Fund",
                "Baroda BNP Paribas Mutual Fund",
            ),
            (
                "Canara Robeco ELSS - Tax Saver Fund",
                "Canara Robeco Mutual Fund",
            ),
            ("Capitalmind Liquid Fund", "Capitalmind Mutual Fund"),
            ("Carnelian Small Cap Fund", "Carnelian Mutual Fund"),
            ("Choice Large & Mid Cap Fund", "Choice Mutual Fund"),
            ("DSP Corporate Bond Fund", "DSP Mutual Fund"),
            ("Edelweiss Liquid Fund", "Edelweiss Mutual Fund"),
            (
                "Franklin India Banking & PSU Debt Fund",
                "Franklin Templeton Mutual Fund",
            ),
            ("Groww ELSS Tax Saver Fund", "Groww Mutual Fund"),
            ("HDFC Banking and PSU Debt Fund", "HDFC Mutual Fund"),
            ("Helios Flexi Cap Fund", "Helios Mutual Fund"),
            ("HSBC ELSS Tax saver Fund", "HSBC Mutual Fund"),
            (
                "ICICI Prudential Corporate Bond Fund",
                "ICICI Prudential Mutual Fund",
            ),
            ("Invesco India Contra Fund", "Invesco Mutual Fund"),
            ("ITI Banking & PSU Debt Fund", "ITI Mutual Fund"),
            ("JioBlackRock Flexi Cap Fund", "Jio BlackRock Mutual Fund"),
            ("JM Money Market Fund", "JM Financial Mutual Fund"),
            (
                "Kotak Banking and PSU Debt Fund",
                "Kotak Mahindra Mutual Fund",
            ),
            ("LAKSHYA OVERNIGHT FUND", "Lakshya Mutual Fund"),
            ("LIC MF Liquid Fund", "LIC Mutual Fund"),
            (
                "Mahindra Manulife Overnight Fund",
                "Mahindra Manulife Mutual Fund",
            ),
            ("Mirae Asset Contra Fund", "Mirae Asset Mutual Fund"),
            ("Monarch Overnight Fund", "Monarch Mutual Fund"),
            ("Motilal Oswal Liquid Fund", "Motilal Oswal Mutual Fund"),
            ("Navi Liquid Fund", "Navi Mutual Fund"),
            (
                "Nippon India Corporate Bond Fund",
                "Nippon India Mutual Fund",
            ),
            ("NJ ELSS Tax Saver Fund", "NJ Mutual Fund"),
            ("Old Bridge Flexi Cap Fund", "Old Bridge Mutual Fund"),
            ("PGIM India Corporate Bond Fund", "PGIM India Mutual Fund"),
            ("Parag Parikh Liquid Fund", "PPFAS Mutual Fund"),
            ("quant Gilt Fund", "quant Mutual Fund"),
            ("Quantum Dynamic Term Fund", "Quantum Mutual Fund"),
            ("Samco ELSS Tax Saver Fund", "Samco Mutual Fund"),
            ("SBI Corporate Bond Fund", "SBI Mutual Fund"),
            ("Shriram ELSS Tax Saver Fund", "Shriram Mutual Fund"),
            ("Sundaram Corporate Bond Fund", "Sundaram Mutual Fund"),
            ("Tata Corporate Bond Fund", "Tata Mutual Fund"),
            ("Taurus Liquid Fund", "Taurus Mutual Fund"),
            (
                "The Wealth Company Liquid Fund",
                "The Wealth Company Mutual Fund",
            ),
            ("TRUSTMF CORPORATE BOND FUND", "Trust Mutual Fund"),
            ("UNIFI LIQUID FUND", "Unifi Mutual Fund"),
            ("Union Corporate Bond Fund", "Union Mutual Fund"),
            (
                "UTI - Bond Fund ( Segregated - 17022020 )",
                "UTI Mutual Fund",
            ),
            (
                "WhiteOak Capital Contra Fund",
                "WhiteOak Capital Mutual Fund",
            ),
            (
                "Zerodha CASE Nifty 1D Rate Liquid ETF",
                "Zerodha Mutual Fund",
            ),
            ("ASK Liquid Fund", "ASK Mutual Fund"),
            (
                "IL&FS Infrastructure Debt Fund Series 1",
                "IL&FS Mutual Fund",
            ),
        ];
        assert_eq!(listed.len(), HOUSES.len());
        // Names that do not begin with their house's.
        let others = [
            (
                "Templeton India Value Fund",
                "Franklin Templeton Mutual Fund",
            ),
            ("BHARAT Bond ETF April 2031", "Edelweiss Mutual Fund"),
            ("BHARAT 22 ETF", "ICICI Prudential Mutual Fund"),
            ("CPSE ETF", "Nippon India Mutual Fund"),
            ("IDFC Banking Debt Fund", "Bandhan Mutual Fund"),
        ];
        for (scheme, house) in listed.into_iter().chain(others) {
            assert_eq!(of(scheme).map(|h| h.name), Some(house), "{scheme}");
        }
        assert!(of("Alpha Liquid Fund").is_none());
    }
}
