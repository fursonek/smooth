//! Search conversions use a single daily table. No amounts go over the wire.
use std::collections::HashMap;

#[derive(Debug, PartialEq)]
pub struct Conversion {
    pub amount: f64,
    pub from: String,
    pub to: String,
}

fn code(s: &str) -> Option<String> {
    match s {
        "$" => Some("USD".into()),
        "€" => Some("EUR".into()),
        "₽" => Some("RUB".into()),
        _ if s.len() == 3 && s.bytes().all(|b| b.is_ascii_alphabetic()) => Some(s.to_ascii_uppercase()),
        _ => None,
    }
}

/// `100 usd`, `2,5eur rub` or `100 USD to EUR`.
pub fn parse(q: &str) -> Option<Conversion> {
    let q = q.trim();
    let end = q.find(|c: char| !c.is_ascii_digit() && !matches!(c, ',' | '.'))?;
    let amount = q[..end].replace(',', ".").parse::<f64>().ok()?;
    if !amount.is_finite() {
        return None;
    }
    let mut words = q[end..].split_whitespace();
    let from = code(words.next()?)?;
    // Avoid starting a network lookup for unrelated searches like "10 min" or "1 txt".
    const CODES: &str = "RUB AUD AZN DZD GBP AMD BHD BYN BOB BRL HUF VND HKD GEL DKK AED USD EUR EGP INR IDR IRR KZT CAD QAR KGS CNY CUP MDL MNT NGN NZD NOK OMR PLN SAR RON XDR SGD TJS THB BDT TRY TMT UZS UAH CZK SEK CHF ETB RSD ZAR KRW JPY MMK";
    if !CODES.split_whitespace().any(|c| c == from) {
        return None;
    }
    let to = match words.next() {
        None => "RUB".into(),
        Some(w) if w.eq_ignore_ascii_case("to") || w == "в" => code(words.next()?)?,
        Some(w) => code(w)?,
    };
    (words.next().is_none() && from != to).then_some(Conversion { amount, from, to })
}

pub struct Rates {
    pub date: String,
    rubles: HashMap<String, f64>,
}

impl Rates {
    /// Only read ASCII fields in the Bank of Russia's Windows-1251 feed.
    /// Value is quoted for Nominal units (e.g. 100 JPY), not always one.
    pub fn from_xml(xml: &str) -> Option<Self> {
        let (_, table) = xml.split_once("<ValCurs ")?;
        let (header, body) = table.split_once('>')?;
        let date = header.split_once("Date=\"")?.1.split_once('"')?.0;
        if date.len() != 10 || !date.bytes().enumerate().all(|(i, b)| if i == 2 || i == 5 { b == b'.' } else { b.is_ascii_digit() }) {
            return None;
        }
        let mut rubles = HashMap::from([("RUB".into(), 1.0)]);
        for item in body.split_once("</ValCurs>")?.0.split("<Valute ").skip(1) {
            let row = item.split_once("</Valute>")?.0;
            let field = |key: &str| row.split_once(&format!("<{key}>"))?.1.split_once(&format!("</{key}>")).map(|(s, _)| s.trim());
            let symbol = code(field("CharCode")?)?;
            let value = field("Value")?.replace(',', ".").parse::<f64>().ok()?;
            let nominal = field("Nominal")?.parse::<u32>().ok()?;
            if !value.is_finite() || value <= 0.0 || nominal == 0 || rubles.insert(symbol, value / nominal as f64).is_some() {
                return None;
            }
        }
        (rubles.len() > 1).then(|| Self { date: date.into(), rubles })
    }

    pub fn convert(&self, c: &Conversion) -> Option<f64> {
        let result = c.amount * self.rubles.get(&c.from)? / self.rubles.get(&c.to)?;
        result.is_finite().then_some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const XML: &str = r#"<ValCurs Date="01.02.2026">
        <Valute ID="a"><CharCode>USD</CharCode><Nominal>1</Nominal><Value>80,00</Value></Valute>
        <Valute ID="b"><CharCode>JPY</CharCode><Nominal>100</Nominal><Value>50,00</Value></Valute></ValCurs>"#;

    #[test]
    fn default_rubles_and_cross_rates() {
        let rates = Rates::from_xml(XML).unwrap();
        let value = |s| rates.convert(&parse(s).unwrap());
        assert_eq!(rates.date, "01.02.2026");
        assert_eq!(value("2,5 usd"), Some(200.0));
        assert_eq!(value("100JPY"), Some(50.0));
        assert_eq!(value("80 ₽ USD"), Some(1.0));
        assert_eq!(value("1 USD to JPY"), Some(160.0));
        assert_eq!(value("1 $ в jpy"), Some(160.0));
        assert_eq!(value("1 usd xyz"), None);
    }

    #[test]
    fn rejects_bad_queries_and_broken_feeds() {
        for q in ["usd", "10 min", "1 txt", "1.2,3 usd", "1 us", "2+2", "100 USD to", "100 usd eur test", "таймер 10", "1 usd usd"] {
            assert!(parse(q).is_none(), "{q}");
        }
        for s in ["".into(), XML.replace("80,00", "NaN"), XML.replace(">100<", ">0<"), XML.replace("</ValCurs>", "")] {
            assert!(Rates::from_xml(&s).is_none());
        }
    }
}
