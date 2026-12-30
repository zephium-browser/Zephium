import json
from pathlib import Path

from playwright.sync_api import sync_playwright


ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "crates/zephium-search/tests/fixtures/answers"
HOST = ROOT / "crates/zephium-engine/src/host"
SCRIPTS = "\n".join((HOST / name).read_text(encoding="utf-8")
                    for name in ("results_snapshot.js", "answers_snapshot.js", "walls_snapshot.js"))
PROJECT = """
html => {
  const page = new DOMParser().parseFromString(html, "text/html");
  return Object.fromEntries([...page.querySelectorAll("template[id]")].map(sample => {
    const document = new DOMParser().parseFromString(
      '<div id="search">' + sample.innerHTML + '</div>', 'text/html');
    const apply = Reflect.apply;
""" + SCRIPTS + """
    return [sample.id, results("google", 0).slice(1).replace(/^<!--settled-->/, "")];
  }));
}
"""


def replay(engine):
    browser = engine.launch(headless=True)
    try:
        page = browser.new_page(offline=True, service_workers="block")
        page.route("**/*", lambda route: route.abort())
        for fixture in sorted(FIXTURES.glob("*.html")):
            expected = json.loads(fixture.with_suffix(".json").read_text(encoding="utf-8"))
            actual = page.evaluate(PROJECT, fixture.read_text(encoding="utf-8"))
            changed = [key for key in actual.keys() | expected.keys()
                       if actual.get(key) != expected.get(key)]
            if changed:
                raise AssertionError(f"{engine.name} {fixture.name}: {sorted(changed)}")
            print(engine.name, fixture.name, len(actual))
    finally:
        browser.close()


if __name__ == "__main__":
    with sync_playwright() as playwright:
        for engine in (playwright.chromium, playwright.webkit):
            replay(engine)
