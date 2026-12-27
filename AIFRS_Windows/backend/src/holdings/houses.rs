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

pub const HOUSES: [House; 47] = [
    unlisted("360 ONE Mutual Fund", &["360 one "]),
    unlisted("Abakkus Mutual Fund", &["abakkus "]),
    page(
        "Aditya Birla Sun Life Mutual Fund",
        &["aditya birla sun life "],
        "https://mutualfund.adityabirlacapital.com/forms-and-downloads/portfolio",
    ),
    unlisted("Angel One Mutual Fund", &["angel one "]),
    page(
        "Axis Mutual Fund",
        &["axis "],
        "https://www.axismf.com/statutory-disclosures",
    ),
    unlisted("Bajaj Finserv Mutual Fund", &["bajaj finserv "]),
    unlisted("Bandhan Mutual Fund", &["bandhan "]),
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
    unlisted("Canara Robeco Mutual Fund", &["canara robeco "]),
    unlisted("Capitalmind Mutual Fund", &["capitalmind "]),
    unlisted("Choice Mutual Fund", &["choice "]),
    page(
        "DSP Mutual Fund",
        &["dsp "],
        "https://www.dspim.com/mandatory-disclosures/portfolio-disclosures",
    ),
    unlisted("Edelweiss Mutual Fund", &["edelweiss ", "bharat bond "]),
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
    unlisted("Helios Mutual Fund", &["helios "]),
    page(
        "HSBC Mutual Fund",
        &["hsbc "],
        "https://www.assetmanagement.hsbc.co.in/en/mutual-funds/investor-resources/information-library",
    ),
    page(
        "ICICI Prudential Mutual Fund",
        &["icici prudential "],
        "https://www.icicipruamc.com/news-and-media/downloads?currentTabFilter=Disclosures&subCatTabFilter=MonthlyPortfolioDisclosures",
    ),
    unlisted("Invesco Mutual Fund", &["invesco "]),
    page(
        "ITI Mutual Fund",
        &["iti "],
        "https://www.itiamc.com/statuory-disclosure",
    ),
    unlisted(
        "Jio BlackRock Mutual Fund",
        &["jioblackrock ", "jio blackrock "],
    ),
    page(
        "JM Financial Mutual Fund",
        &["jm "],
        "https://www.jmfinancialmf.com/downloads/Portfolio-Disclosure",
    ),
    unlisted("Kotak Mahindra Mutual Fund", &["kotak "]),
    unlisted("LIC Mutual Fund", &["lic "]),
    unlisted("Mahindra Manulife Mutual Fund", &["mahindra manulife "]),
    home(
        "Mirae Asset Mutual Fund",
        &["mirae asset "],
        "https://www.miraeassetmf.co.in/",
    ),
    unlisted("Motilal Oswal Mutual Fund", &["motilal oswal "]),
    page(
        "Navi Mutual Fund",
        &["navi "],
        "https://navi.com/mutual-fund/downloads/portfolio",
    ),
    page(
        "Nippon India Mutual Fund",
        &["nippon india ", "cpse etf"],
        "https://mf.nipponindiaim.com/investor-service/downloads/factsheet-portfolio-and-other-disclosures",
    ),
    unlisted("NJ Mutual Fund", &["nj "]),
    unlisted("Old Bridge Mutual Fund", &["old bridge "]),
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
    unlisted("Samco Mutual Fund", &["samco "]),
    page(
        "SBI Mutual Fund",
        &["sbi "],
        "https://www.sbimf.com/portfolios",
    ),
    unlisted("Shriram Mutual Fund", &["shriram "]),
    unlisted("Sundaram Mutual Fund", &["sundaram "]),
    downloaded(
        "Tata Mutual Fund",
        &["tata "],
        "https://www.tatamutualfund.com/schemes-related/portfolio",
    ),
    unlisted("Taurus Mutual Fund", &["taurus "]),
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
    page(
        "Zerodha Mutual Fund",
        &["zerodha "],
        "https://www.zerodhafundhouse.com/resources/disclosures",
    ),
];

/// The house whose scheme `name` is.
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

    #[test]
    fn scheme_names_find_their_house() {
        for (scheme, house) in [
            (
                "Aditya Birla Sun Life Flexi Cap Fund",
                "Aditya Birla Sun Life Mutual Fund",
            ),
            ("Axis Bluechip Fund - Direct Plan", "Axis Mutual Fund"),
            ("HDFC Flexi Cap Fund", "HDFC Mutual Fund"),
            (
                "ICICI Prudential Value Discovery Fund",
                "ICICI Prudential Mutual Fund",
            ),
            ("Kotak Emerging Equity Fund", "Kotak Mahindra Mutual Fund"),
            ("Mirae Asset Large Cap Fund", "Mirae Asset Mutual Fund"),
            ("Nippon India Small Cap Fund", "Nippon India Mutual Fund"),
            ("quant Small Cap Fund", "quant Mutual Fund"),
            ("Quantum Long Term Equity Value Fund", "Quantum Mutual Fund"),
            ("SBI Contra Fund", "SBI Mutual Fund"),
            (
                "Templeton India Value Fund",
                "Franklin Templeton Mutual Fund",
            ),
            ("UTI Nifty 50 Index Fund", "UTI Mutual Fund"),
            ("Parag Parikh Flexi Cap Fund", "PPFAS Mutual Fund"),
            ("Tata Small Cap Fund", "Tata Mutual Fund"),
            ("Union Flexi Cap Fund", "Union Mutual Fund"),
        ] {
            assert_eq!(of(scheme).map(|h| h.name), Some(house), "{scheme}");
        }
        assert!(of("Alpha Liquid Fund").is_none());
    }
}
