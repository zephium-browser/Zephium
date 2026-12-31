//! What is in a food, from Open Food Facts (ODbL, pictures CC BY-SA). A name
//! is looked up by its search service, and the product then by its code.

use serde::Deserialize;
use serde_json::Value;
use zephium_core::thing::{Credit, Fact};

use crate::{
    about,
    net::{self, Failed, Net},
    say::Tongue,
    wiki::clip,
    words::fold,
};

const SEARCH: &str = "https://search.openfoodfacts.org/search";
const PRODUCT: &str = "https://world.openfoodfacts.org/api/v2/product";
const PAGE: &str = "https://world.openfoodfacts.org/product";
const PICTURES: &str = "https://images.openfoodfacts.org/";
const SHORT: usize = 80;

#[derive(Deserialize)]
struct Hits {
    #[serde(default)]
    hits: Vec<Value>,
}

/// Each nutrient per 100 g: its field, its unit and its name.
const NUTRIENTS: [(&str, &str, [&str; 3]); 7] = [
    ("energy-kcal", "kcal", ["Energy", "Energia", "Energie"]),
    ("fat", "g", ["Fat", "Tłuszcz", "Fett"]),
    (
        "saturated-fat",
        "g",
        ["Saturated", "w tym nasycone", "davon gesättigt"],
    ),
    (
        "carbohydrates",
        "g",
        ["Carbohydrate", "Węglowodany", "Kohlenhydrate"],
    ),
    ("sugars", "g", ["Sugars", "w tym cukry", "davon Zucker"]),
    ("proteins", "g", ["Protein", "Białko", "Eiweiß"]),
    ("salt", "g", ["Salt", "Sól", "Salz"]),
];

/// The allergens the law has named, as Open Food Facts tags them.
const ALLERGENS: [(&str, [&str; 3]); 14] = [
    ("en:gluten", ["gluten", "gluten", "Gluten"]),
    ("en:milk", ["milk", "mleko", "Milch"]),
    ("en:eggs", ["eggs", "jaja", "Eier"]),
    ("en:nuts", ["nuts", "orzechy", "Schalenfrüchte"]),
    ("en:peanuts", ["peanuts", "orzeszki ziemne", "Erdnüsse"]),
    ("en:soybeans", ["soya", "soja", "Soja"]),
    ("en:fish", ["fish", "ryby", "Fisch"]),
    (
        "en:crustaceans",
        ["crustaceans", "skorupiaki", "Krebstiere"],
    ),
    ("en:molluscs", ["molluscs", "mięczaki", "Weichtiere"]),
    ("en:celery", ["celery", "seler", "Sellerie"]),
    ("en:mustard", ["mustard", "gorczyca", "Senf"]),
    ("en:sesame-seeds", ["sesame", "sezam", "Sesam"]),
    (
        "en:sulphur-dioxide-and-sulphites",
        ["sulphites", "siarczyny", "Sulfite"],
    ),
    ("en:lupin", ["lupin", "łubin", "Lupinen"]),
];

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => clip(text, SHORT),
        // Brands come as a list, each with its language.
        Value::Array(list) => clip(
            &list
                .iter()
                .filter_map(Value::as_str)
                .map(|one| one.strip_prefix("xx:").unwrap_or(one))
                .collect::<Vec<_>>()
                .join(", "),
            SHORT,
        ),
        _ => String::new(),
    }
}

fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|n| (0.0..100_000.0).contains(n))
}

/// Words a name may add and still be of the plain thing.
const PLAIN: [&str; 6] = [
    "the",
    "original",
    "classic",
    "oryginalne",
    "klasyczne",
    "das",
];

/// Whether this is the thing that was asked and not one made with it: its
/// name carries every word asked, in any of its endings, and nothing beside
/// them but its maker. "Banana" answers "banan"; "banana purée" does not.
fn is_of(product: &Value, asked: &str) -> bool {
    let split = |text: &str| -> Vec<String> {
        fold(text)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let name = split(&text(&product["product_name"]));
    let brands = split(&text(&product["brands"]));
    let asked = split(asked);
    let same = |said: &String, word: &String| {
        let long = said.chars().count();
        let stem: String = said.chars().take(long.saturating_sub(2).max(3)).collect();
        word.starts_with(&stem) && word.chars().count() <= long + 2
    };
    let carried = asked
        .iter()
        .all(|said| name.iter().chain(&brands).any(|word| same(said, word)));
    let nothing_more = name.iter().all(|word| {
        brands.contains(word)
            || PLAIN.contains(&word.as_str())
            || asked.iter().any(|said| same(said, word))
    });
    carried && nothing_more && !name.is_empty()
}

/// The one entry that speaks for those of this name. Anyone may write one, so
/// of three or more most have to agree on the energy, and fewer are believed only of a
/// product many have scanned: a name of plain fruit gathers figures that are
/// all over, and then nothing is said.
fn agreed<'a>(hits: &'a [Value], name: &str) -> Option<&'a Value> {
    let energy = |hit: &Value| number(&hit["nutriments"]["energy-kcal_100g"]);
    let scans = |hit: &Value| hit["unique_scans_n"].as_u64().unwrap_or_default();
    let of_name: Vec<(f64, &Value)> = hits
        .iter()
        .filter(|hit| is_of(hit, name))
        .filter_map(|hit| Some((energy(hit)?, hit)))
        .collect();
    let mut energies: Vec<f64> = of_name.iter().map(|(kcal, _)| *kcal).collect();
    energies.sort_by(f64::total_cmp);
    let middle = *energies.get(energies.len() / 2)?;
    let near: Vec<&Value> = of_name
        .iter()
        .filter(|(kcal, _)| (kcal - middle).abs() <= middle * 0.2)
        .map(|(_, hit)| *hit)
        .collect();
    let many = of_name.len() >= 3 && near.len() * 2 > of_name.len();
    // Of equals the first, which the search holds closest.
    near.into_iter()
        .rev()
        .max_by_key(|hit| scans(hit))
        .filter(|hit| many || of_name.len() < 3 && scans(hit) >= 10)
}

/// The code of the product of this name.
async fn found(net: &Net, name: &str, tongue: Tongue) -> Result<Option<String>, Failed> {
    // The search reads these signs as its own.
    let plain: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let languages = format!("{},en", tongue.code());
    let url = net::url(
        SEARCH,
        &[
            ("q", plain.as_str()),
            ("page_size", "20"),
            ("langs", &languages),
            (
                "fields",
                "code,product_name,brands,nutriments,unique_scans_n",
            ),
        ],
    )?;
    let reply: Hits = net.json(&url).await?.ok_or(Failed)?;
    Ok(agreed(&reply.hits, name)
        .and_then(|hit| hit["code"].as_str())
        .filter(|code| code.len() <= 24 && code.bytes().all(|b| b.is_ascii_digit()))
        .map(str::to_owned))
}

pub(super) async fn of(
    net: &Net,
    name_or_code: &str,
    tongue: Tongue,
) -> Result<Option<Fact>, Failed> {
    let code = if about::barcode(name_or_code) {
        name_or_code.to_owned()
    } else {
        match found(net, name_or_code, tongue).await? {
            Some(code) => code,
            None => return Ok(None),
        }
    };
    let mut url = net::under(PRODUCT, &format!("{code}.json"))?;
    let own = format!("product_name_{}", tongue.code());
    let fields = format!(
        "product_name,{own},brands,quantity,nutriments,allergens_tags,image_front_small_url"
    );
    url.query_pairs_mut().append_pair("fields", &fields);
    let Some(reply) = net.json::<Value>(&url).await? else {
        return Ok(None);
    };
    let product = &reply["product"];
    let name = Some(text(&product[own.as_str()]))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| text(&product["product_name"]));
    let amount = |value: f64| {
        let written = format!("{}", (value * 10.0).round() / 10.0);
        match tongue {
            Tongue::En => written,
            _ => written.replace('.', ","),
        }
    };
    let mut rows: Vec<(String, String)> = NUTRIENTS
        .iter()
        .filter_map(|(field, unit, names)| {
            let value = number(&product["nutriments"][format!("{field}_100g")])?;
            let value = format!("{} {unit}", amount(value));
            Some((names[tongue as usize].to_owned(), value))
        })
        .collect();
    if name.is_empty() || rows.is_empty() {
        return Ok(None);
    }
    let per = tongue.pick("per 100 g", "w 100 g", "je 100 g");
    let is = number(&product["nutriments"]["energy-kcal_100g"]).map_or_else(
        || per.to_owned(),
        |kcal| format!("{} kcal {per}", amount(kcal)),
    );
    // Only what is named: none named is not the same as none in it.
    let allergens: Vec<&str> = product["allergens_tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|tag| ALLERGENS.iter().find(|(known, _)| *known == tag))
        .map(|(_, names)| names[tongue as usize])
        .collect();
    if !allergens.is_empty() {
        let label = tongue.pick("Allergens", "Alergeny", "Allergene");
        rows.push((label.to_owned(), allergens.join(", ")));
    }
    let also: Vec<String> = [text(&product["brands"]), text(&product["quantity"])]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect();
    let picture = product["image_front_small_url"]
        .as_str()
        .filter(|url| url.starts_with(PICTURES) && url.len() <= 300)
        .unwrap_or_default()
        .to_owned();
    let page = format!("{PAGE}/{code}");
    let mut from = vec![Credit::new("Open Food Facts, ODbL", page.clone())];
    if !picture.is_empty() {
        from.push(Credit::new(
            "Open Food Facts contributors, CC BY-SA 3.0",
            page.clone(),
        ));
    }
    Ok(Some(Fact {
        name,
        is,
        also: also.join(", "),
        rows,
        url: page,
        picture,
        from,
        ..Fact::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_made_with_what_was_asked_is_not_it() {
        let is = |name: &str, brand: &str, asked: &str| {
            let product = serde_json::json!({ "product_name": name, "brands": brand });
            is_of(&product, asked)
        };
        assert!(is("Banana", "", "banan"));
        assert!(is("Ptasie Mleczko", "E. Wedel", "ptasie mleczko"));
        assert!(is("The Original Oreo", "Cristie", "oreo"));
        assert!(is("Nutella", "Ferrero", "nutelli"));
        assert!(!is("Petit Pot Bananes 2x130g", "Blédina", "banan"));
        assert!(!is("Jajko, szynka, ogórek", "Tomcio Paluch", "jajko"));
        assert!(!is("Banana chips", "", "banana"));
    }

    #[test]
    fn entries_that_disagree_say_nothing() {
        let hit = |kcal: f64, scans: u64| {
            serde_json::json!({
                "product_name": "Banana",
                "unique_scans_n": scans,
                "nutriments": { "energy-kcal_100g": kcal },
            })
        };
        let stray = [hit(361.0, 1), hit(81.0, 8), hit(346.0, 1), hit(1.0, 0)];
        assert_eq!(agreed(&stray, "banana"), None);
        let close = [hit(89.0, 1), hit(300.0, 9), hit(92.0, 4)];
        assert_eq!(agreed(&close, "banana"), Some(&close[2]));
        assert_eq!(agreed(&[hit(89.0, 2)], "banana"), None);
        assert!(agreed(&[hit(89.0, 30)], "banana").is_some());
    }
}
