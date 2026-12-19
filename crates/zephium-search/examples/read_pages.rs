//! Reads the pages named on the command line the way the search map does and
//! prints what each says about itself.
use zephium_public_fetch::{PublicReader, RouteSource};

#[tokio::main]
async fn main() {
    let routes = RouteSource::new(&tokio::runtime::Handle::current());
    routes.set_app_proxy(None);
    let mut ready = routes.changed();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), ready.changed()).await;
    let pages = zephium_search::Pictures::new(&PublicReader::new(Default::default(), routes));
    for raw in std::env::args().skip(1) {
        let Ok(url) = raw.parse() else { continue };
        let start = std::time::Instant::now();
        match pages.detail(&url).await {
            Err(e) => println!("\n{raw}\n  {e} {:?}", start.elapsed()),
            Ok(d) => {
                println!("\n{raw} {:?}", start.elapsed());
                println!(
                    "  site {:?} icon {:?}",
                    d.site,
                    d.icon.map(|u| u.to_string())
                );
                println!("  picture {:?}", d.picture.map(|p| p.url.to_string()));
                println!("  text {:?}", d.text);
                println!("  lead {:?}", d.lead);
                println!(
                    "  price {:?} stock {:?} rating {:?} seconds {:?} by {:?} on {:?}",
                    d.price.map(|p| format!("{} {}", p.amount, p.currency)),
                    d.in_stock,
                    d.rating,
                    d.seconds,
                    d.author,
                    d.published
                );
                println!("  facts {:?}", d.facts);
                println!(
                    "  parts {:?}",
                    d.parts.iter().map(|p| &p.name).collect::<Vec<_>>()
                );
            }
        }
    }
}
