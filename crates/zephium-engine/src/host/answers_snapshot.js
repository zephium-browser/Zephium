const jsonText = JSON.stringify;
const noPrototype = Object.setPrototypeOf;
function answerSnapshot(find, listed, sized, thumb, siteMark) {
  const hidden = hiddenText + ',#tads,#tadsb,[data-text-ad],[data-ad-client],.uEierd,.commercial-unit-desktop-top,a[rel~="sponsored"],[data-type="ad"],[aria-label="Sponsored"],[aria-label="Sponsorisé"],[aria-label="Annonces"],[aria-label="AI Overview"],[data-attrid="wa:/description"]';
  const visible = (el) => el && !within(el, hidden);
  const field = (el, size = 160) => {
    if (!visible(el)) return;
    const value = words(el, size + 1, null, hidden);
    if (value && value.length <= size) return value;
  };
  const read = (root, selector, size) => field(select(root, selector), size);
  const prop = (el, name, size = 2048) => {
    if (!visible(el)) return;
    const value = attribute(el, name);
    if (value && value.length <= size) return value;
  };
  const href = (root, selector) => prop(select(root, selector), "href");
  const photo = (image) => {
    const source = prop(image, "data-src") || prop(image, "src");
    if (source && apply(test, /^https:\/\//i, [source])) return source;
    // The page gives it a moment later. In its lists it already is.
    return listed(prop(image, "id", 128)) || listed(prop(image, "data-iid", 128)) || undefined;
  };
  const rows = noPrototype([], null);
  const add = (value) => {
    if (rows.length < 40) rows[rows.length] = noPrototype(value, null);
  };
  const list = (root, selector, limit, project) => {
    const result = noPrototype([], null);
    if (!root) return result;
    const nodes = apply(many, root, [selector]);
    for (let i = 0; i < limit; i++) {
      const node = apply(item, nodes, [i]);
      if (!node) break;
      if (!visible(node)) continue;
      const record = project(node);
      if (record) result[result.length] = noPrototype(record, null);
    }
    return result;
  };
  const search = find("#search, #rso, main");
  // It searched for other words than these, and says so above the rows.
  const instead = field(find("#fprsl"), 512) ||
    field(find('#topstuff [role="heading"] + a[href^="/search?"]'), 512);
  if (instead) add({ kind: "instead", words: instead });
  const oneVisible = (root, selector) => {
    if (!root) return;
    const nodes = apply(many, root, [selector]);
    let only;
    for (let i = 0; i <= 8; i++) {
      const node = apply(item, nodes, [i]);
      if (!node) return only;
      if (!visible(node)) continue;
      if (only) return;
      only = node;
    }
  };
  const weather = find("#wob_wc");
  if (visible(weather)) {
    const primary = select(weather, "#wob_tm");
    const alternate = select(weather, "#wob_ttm");
    const active = visible(primary) ? primary : alternate;
    const index = active === primary ? 0 : 1;
    const selected = (root, selector, size) => {
      if (!root) return;
      const nodes = apply(many, root, [selector]);
      if (apply(item, nodes, [2]) || visible(apply(item, nodes, [1 - index]))) return;
      return field(apply(item, nodes, [index]), size);
    };
    // The unit in use is plain words, and the other one a link.
    const unit = selected(weather, ".wob-unit .wob_t", 8) ||
      field(oneVisible(weather, '.wob-unit span.wob_t[aria-disabled=true]'), 8) ||
      field(oneVisible(weather, '[role=radio][aria-checked=true],[aria-pressed=true],[data-attrid=temperature_unit]'), 8);
    const location = field(find("#wob_loc"));
    const place = !location || apply(test, /^(weather|météo)$/i, [location])
      ? read(weather, '[data-attrid=location],[itemprop=addressLocality]') : location;
    // Each hour is named in both units, inside a drawing. Rain is told for the
    // same hours in the same order, and wind for every third of them.
    const hours = noPrototype([], null);
    const named = apply(many, weather, ['#wob_gs text[aria-label]']);
    const wet = apply(many, weather, ['#wob_pg .wob_hw [aria-label]']);
    const blown = apply(many, weather, ['#wob_wg .wob_hw']);
    const label = (el) => {
      const said = el && attribute(el, "aria-label");
      return said && said.length <= 96 ? said : "";
    };
    let blows = 0;
    for (let i = 0; unit && i < 480 && hours.length < 192; i++) {
      const el = apply(item, named, [i]);
      if (!el) break;
      const said =
        apply(test, /^([−-]?\d{1,3})\s*°\s*(C|F)[a-zé]*\s+(.*?(\d{1,2}(?::\d\d)?(?:\s*[ap]m)?))$/i, [label(el)]);
      if (!said || "°" + said[2] !== unit) continue;
      const hour = noPrototype({ at: said[4], temperature: said[1] }, null);
      const rain = apply(test, /^(\d{1,3})\s*%\s+(.*)$/, [label(apply(item, wet, [hours.length]))]);
      if (rain && rain[2] === said[3]) hour.rain = rain[1];
      let blow = apply(item, blown, [blows]);
      while (blow && !visible(blow) && blows < 192) blow = apply(item, blown, [++blows]);
      const wind = apply(test, /^(\d{1,3}\s*(?:mph|km\/h|m\/s))\s.*?(\S+\s+\d{1,2}(?::\d\d)?(?:\s*[ap]m)?)$/i,
        [label(oneVisible(blow, ".wob_t"))]);
      if (wind && wind[2] === said[3]) {
        blows++;
        hour.wind = wind[1];
        // Unturned its arrow points to the east.
        const turned = apply(test, /rotate\((-?\d{1,4})deg\)/, [attribute(select(blow, "img"), "style") || ""]);
        if (turned) hour.turned = turned[1];
      }
      hours[hours.length] = hour;
    }
    // A page nobody looks at does not draw them. It brings the same hours along
    // as data, without the way the wind blows.
    const scripts = hours.length ? null : apply(all, doc, ["script:not([src])"]);
    let rest = "";
    for (let i = 0; scripts && unit && !rest && i < 400; i++) {
      const script = apply(item, scripts, [i]);
      if (!script) break;
      const text = apply(first, script, []);
      const told = text && apply(test, /\\x22wobhl\\x22:\[([^\]]{2,160000})\]/,
        [apply(substring, text, [0, 2000000])]);
      if (told) rest = told[1];
    }
    const degrees = index ? /\\x22ttm\\x22:\\x22(-|−|\\{1,2}u2212)?(\d{1,3})\\x22/ : /\\x22tm\\x22:\\x22(-|−|\\{1,2}u2212)?(\d{1,3})\\x22/;
    const speed = index ? /\\x22tws\\x22:\\x22(\d{1,3}\s*(?:mph|km\/h|m\/s))\\x22/ : /\\x22ws\\x22:\\x22(\d{1,3}\s*(?:mph|km\/h|m\/s))\\x22/;
    while (rest && hours.length < 192) {
      const one = apply(test, /\\x22dts\\x22:\\x22(?:(?!\\x22).){0,64}?(\d{1,2}(?::\d\d)?)(?:\s|\\{1,2}u202f|\\{1,2}u00a0)*([ap]m)?\\x22,([^}]{0,2000})\}([^]*)$/i, [rest]);
      if (!one) break;
      rest = one[4];
      const warm = apply(test, degrees, [one[3]]);
      if (!warm) continue;
      const hour = noPrototype({ at: one[1] + (one[2] ? " " + one[2] : ""), temperature: (warm[1] ? "-" : "") + warm[2] }, null);
      const rain = apply(test, /\\x22p\\x22:\\x22(\d{1,3})%\\x22/, [one[3]]);
      if (rain) hour.rain = rain[1];
      const wind = apply(test, speed, [one[3]]);
      if (wind) hour.wind = wind[1];
      hours[hours.length] = hour;
    }
    if (visible(active) && !(visible(primary) && visible(alternate)) && (unit === "°C" || unit === "°F")) {
      add({
        kind: "weather", unit, temperature: field(active, 12),
        place, at: read(weather, "#wob_dts"),
        condition: read(weather, "#wob_dc"),
        rain: read(weather, "#wob_pp", 8), humidity: read(weather, "#wob_hm", 8),
        wind: field(oneVisible(weather, "#wob_ws,#wob_tws"), 32),
        hourly: hours.length ? hours : list(weather, '#wob_gs [aria-label]', 32, (el) => {
          const label = prop(el, "aria-label", 96);
          const parts = label && apply(test, /^(\d{1,2}(?::\d\d)?\s*(?:am|pm)?)\s*[:,]\s*([−-]?\d{1,3})\s*°([CF])?$/i, [label]);
          if (parts && (!parts[3] || "°" + parts[3] === unit))
            return { at: parts[1], temperature: parts[2] };
        }),
        days: list(weather, "#wob_dp .wob_df", 10, (day) => {
          const high = selected(select(day, ".gNCp2e,.wob_max"), ".wob_t", 12) ||
            field(oneVisible(select(day, ".ho95cb"), ".wob_t"), 12);
          const low = selected(select(day, ".QrNVmd,.wob_min"), ".wob_t", 12) ||
            field(oneVisible(select(day, ".qGLnBf"), ".wob_t"), 12);
          if (low && high) return {
            name: prop(select(day, "[aria-label]"), "aria-label", 64),
            condition: prop(select(day, "img"), "alt", 128),
            high, low,
          };
        }),
      });
    }
  }
  const clock = find('#search .vk_gy.vk_sh, #search [data-attrid="local_time"],#rso [data-attrid="local_time"]');
  if (visible(clock)) {
    const box = within(clock, ".vk_c,.kp-wholepage,.xpdopen,[data-attrid=local_time]");
    const heading = read(box, ".vk_gy.vk_sh,[data-attrid=location],[role=heading]");
    const place = heading && apply(test, /^(?:Time in|Hora (?:local )?en|Czas (?:lokalny )?(?:w|we)|Ortszeit in|Heure (?:locale )?[àa])\s+(.+)$/i, [heading]);
    if (place) add({
      kind: "time", clock: read(box, ".vk_bk.dDoNo,[data-attrid=time],time[role=timer],[role=timer]", 24),
      date: read(box, ".vk_gy.vk_sh + div,.vk_gy.vk_sh ~ .vk_gy,time"),
      place: place[1],
    });
  }
  const zones = find('[data-attrid=time_converter],[data-attrid=time_zone_converter]');
  if (visible(zones)) {
    const pair = list(zones, '[role=row],[data-attrid=time_zone]', 3, (row) => ({
      kind: "time", clock: field(oneVisible(row, "time,[data-attrid=time]"), 24),
      place: field(oneVisible(row, "[data-attrid=location],[data-attrid=zone],[role=rowheader]"), 96),
    }));
    if (pair.length === 2 && pair[0].place !== pair[1].place &&
        pair[0].clock && pair[1].clock && pair[0].place && pair[1].place) {
      add(pair[0]); add(pair[1]);
    }
  }
  const result = find("#cwos");
  if (visible(result)) {
    const calculator = within(result, "#wtw,.tyYmIf,.vk_c,.xpdopen,#rso");
    add({ kind: "sum", expression: read(calculator, ".vUGUtc,.XH1CIc", 256), result: field(result, 128) });
  }
  const exchange = find("#search .DFlfde.SwHCTb");
  const currency = find("#knowledge-currency__updatable-data-column,[data-attrid=currency_converter]") || (exchange && within(exchange, ".card-section"));
  if (visible(currency)) {
    // Some layouts put the currency name alone in the first span.
    const firstLabel = select(currency, ".vLqKYe");
    const firstText = field(firstLabel, 96);
    const named = firstText && apply(test, /[a-zÀ-ž]/i, [firstText]);
    const sentence = named && field(apply(parent, firstLabel, []), 192);
    const amount = sentence && apply(test, /^([0-9][0-9.,\s]*?)\s+(.+?)\s*(?:=|equals|équivaut à|vaut)$/i, [sentence]);
    add({
      kind: "currency",
      from: read(currency, "[data-attrid=from_amount]", 64) ||
        (named ? (amount && amount[2] === firstText ? amount[1] : undefined) : firstText),
      from_unit: read(currency, "[data-attrid=from_unit]", 96) || (named ? firstText : read(currency, ".MWvIVe", 96)),
      to: read(currency, ".DFlfde.SwHCTb,[data-attrid=to_amount]", 64),
      to_unit: read(currency, ".MWvIVe[role],.DFlfde ~ .MWvIVe,.SwHCTb + span,[data-attrid=to_unit]", 96),
    });
  }
  // A price with what it did today and a day's line. A share has it under its
  // name, a coin in a box that also changes money, and a pair of moneys that
  // was asked as a sum is answered as one already.
  const stock = find("[data-attrid=Price]");
  const quoted = stock || (!visible(currency) && find("[data-attrid=Converter]"));
  if (visible(quoted)) {
    const box = within(quoted, ".EyBRub,[id^=knowledge-finance],[id^=crypto-updatable]") || quoted;
    // The change is drawn for the eye and said to a voice in other words.
    const drawn = (selector) => {
      const part = select(box, selector);
      return (part && words(part, 32, null, unseen)) || undefined;
    };
    const price = read(quoted, "[jsname=L3mUVe],.pclqee", 32);
    const percent = drawn("[jsname=rfaVEf]");
    if (price && percent) {
      const at = select(box, "[jsname=ihIZgd]");
      // The first line is the day itself, and what traded after it is another.
      const path = select(box, "svg.uch-psvg path.range-normal-line") ||
        select(box, "svg.uch-psvg path[stroke]");
      const shape = path && attribute(path, "d");
      add({
        kind: "market", price, percent, change: drawn("[jsname=SwWl3d],[jsname=qRSVye]"),
        unit: read(quoted, "[jsname=T3Us2d],.pclqee + span", 12),
        when: at ? field(apply(parent, at, []), 64) : read(box, ".ciceSb > span", 64),
        facts: list(box, "tr", 12, (row) => ({
          label: read(row, "td", 48), value: read(row, "td + td", 32),
        })),
        line: shape && shape.length <= 16384 ? shape : undefined,
        frame: shape ? attribute(within(path, "svg"), "viewBox") : undefined,
      });
    }
  }
  // Standings: a head of short names, and a row for each that names itself.
  const standings = apply(many, find("html"), ["table:has(th [aria-hidden]):has(tr[aria-label])"]);
  for (let i = 0, kept = 0; kept < 2 && i < 8; i++) {
    const table = apply(item, standings, [i]);
    if (!table) break;
    if (!visible(table)) continue;
    // Each column is drawn short and told whole, so only what is drawn counts.
    const heads = apply(many, table, ["th"]);
    let at = -1;
    const columns = noPrototype([], null);
    const rows = list(table, "tr[aria-label]", 20, (row) => {
      const name = prop(row, "aria-label", 96);
      const cells = apply(many, row, ["td"]);
      for (let j = 0; at < 0 && j < 4; j++)
        if (field(apply(item, cells, [j]), 96) === name) at = j;
      if (!name || at < 0 || field(apply(item, cells, [at]), 96) !== name) return;
      const values = noPrototype([], null);
      for (let j = at + 1; j < 24 && j < at + 17; j++) {
        if (!apply(item, heads, [j])) break;
        values[values.length] = field(apply(item, cells, [j]), 16) || "";
      }
      const img = select(row, "img");
      const source = img ? attribute(img, "data-src") || attribute(img, "src") : "";
      return {
        name, values, place: field(apply(item, cells, [at - 1]), 4),
        badge: apply(test, /^\/\/ssl\./, [source]) ? "https:" + source : photo(img),
        own: apply(matches, row, [".imso-medium-font"]) || undefined,
      };
    });
    if (at < 0 || rows.length < 2) continue;
    for (let j = at + 1; j < 24 && j < at + 17; j++) {
      const head = apply(item, heads, [j]);
      if (!head) break;
      const short = select(head, "[aria-hidden=true]");
      columns[columns.length] = (short ? words(short, 16, null, unseen) : field(head, 16)) || "";
    }
    const widget = within(table, ".rG2Aze,[data-attrid=TLOsrpMatchStandings]");
    add({
      kind: "table", columns, rows,
      name: read(widget, "[role=tab][aria-selected=true]", 96),
    });
    kept++;
  }
  const quantity = find("#search .vk_c_dct");
  const unit = find("#NotFQb,#search [data-attrid=unit_converter]") || (quantity && within(quantity, ".vk_c"));
  if (visible(unit)) {
    const nodes = apply(many, unit, [".vk_c_dct,.rpnBye,[data-attrid=quantity],[role=row]:has([itemprop=unitText])"]);
    const from = apply(item, nodes, [0]);
    const to = apply(item, nodes, [1]);
    if (visible(from) && visible(to) && !apply(item, nodes, [2])) {
      const amount = (node) => read(node, ".dDoNo,[data-attrid=amount],[itemprop=value]", 64);
      const label = (node) => read(node, "option:checked,[data-attrid=unit],[itemprop=unitText]", 96);
      add({
        kind: "units",
        from: amount(from), from_unit: label(from),
        to: amount(to), to_unit: label(to),
      });
    }
  }
  const dictionary = find('[data-dobid="hdw"]');
  if (visible(dictionary)) {
    const entry = within(dictionary, ".lr_container,.lr_dct_ent,[data-dobid=entry],[data-attrid=dictionary],[role=definition],section:has([data-dobid=dfn])");
    add({
      kind: "definition", word: field(dictionary, 128),
      part: read(entry, ".YrbPuc,[data-dobid=pos]", 64),
      meanings: list(entry, '[data-dobid="dfn"]', 8, (part) => ({ text: field(part, 1024) })),
    });
  }
  // Words in another language, and the others that can stand for them.
  const translated = find("#tw-target-text");
  if (visible(translated)) {
    const box = within(translated, "#tw-container,#tw-main") || translated;
    add({
      kind: "translation", said: read(translated, "span", 1024),
      asked: read(box, "#tw-source-text-ta", 1024),
      sound: field(select(box, "#tw-target-rmn.tw-data-text"), 1024),
      language: read(box, ".target-language", 48),
      others: list(box, ".tw-bilingual-entry", 8, (one) => ({
        said: read(one, "[lang]", 128), means: read(one, "[lang] ~ [lang],span ~ div", 256),
      })),
    });
  }
  const match = find("#search .imso_mh__ma-sc-cont");
  if (visible(match)) {
    const box = within(match, ".imso_mh__mh-bd, [data-attrid='sports_match']");
    // DOM order can reverse for a translated or responsive scoreboard.
    // Require one visible participant and score explicitly on each side.
    const side = (which) => {
      const names = list(box, ".imso_mh__" + which + "-tm .imso_mh__tm-nm", 2, (team) => ({ name: field(team, 96) }));
      const scores = list(match, ".imso_mh__" + which + "-tm-sc", 2, (score) => ({ value: field(score, 4) }));
      if (names.length !== 1 || !names[0].name || scores.length !== 1 ||
          !apply(test, /^\d{1,3}$/, [scores[0].value])) return;
      return noPrototype({ id: "kc:/sports/match:score", label: names[0].name, value: scores[0].value }, null);
    };
    const left = side("l"), right = side("r");
    const status = read(box, ".imso_mh__ft-mtch,.imso_mh__lv-mtch", 64);
    if (status && left && right && left.label !== right.label)
      add({ kind: "panel", name: left.label + " – " + right.label, subtitle: status, facts: noPrototype([left, right], null) });
  }
  // Two sides that meet: how it ended, or when they do.
  const meets = list(search, ".imspo_mt__mtc-no", 8, (meet) => {
    const sides = list(meet, "tr:has(.imspo_mt__tt-w):has(img)", 3, (side) => {
      const badge = attribute(select(side, "img"), "src");
      return {
        name: read(side, ".IeDtIc", 96), score: read(side, ".imspo_mt__t-sc .imspo_mt__tt-w", 12),
        badge: badge && apply(test, /^\/\/ssl\./, [badge]) ? "https:" + badge : undefined,
      };
    });
    const recap = select(meet, 'a[href^="/goto?"]');
    if (sides.length === 2) return {
      sides, state: read(meet, ".imspo_mt__match-status", 48),
      day: read(meet, ".imspo_mt__cmd,.imspo_mt__date", 48),
      time: read(meet, ".imspo_mt__pm-inf:not(.imspo_mt__date)", 24),
      cup: read(meet, ".imspo_mt__lg-st-co", 96),
      url: prop(recap, "href"), length: read(recap, ".BBT8Dd", 16),
    };
  });
  if (meets.length) add({ kind: "matches", all: meets });
  // Flights between two towns: who flies, how long and from what price. The
  // days they are for stand in their address.
  const flights = list(search, 'a[href*="/travel/flights?"]:has(.oYQBg)', 6, (one) => ({
    url: prop(one, "href"), line: joined(parts(select(one, ".oYQBg"), 160), 160),
    time: read(one, ".PtB31", 24), price: read(one, ".YK0p7d", 48),
    logo: attribute(select(one, ".oYQBg img"), "src") || undefined,
  }));
  // Those are filled in only once somebody sees them. The airlines' own pages
  // stand under them from the start.
  const sold = flights.length ? flights : list(search, 'a[href^="https://www.google.com/travel/clk/"]:has(.ZhosBf):has(.oYQBg)', 6, (one) => {
    const rows = apply(many, one, [".oYQBg"]);
    return {
      url: prop(one, "href"), airline: read(one, ".ZhosBf", 96), price: read(one, ".YK0p7d", 48),
      line: field(apply(item, rows, [0])), site: field(apply(item, rows, [1]), 96),
      logo: listed(attribute(select(one, "img"), "id")) || siteMark(select(one, "img")) || undefined,
    };
  });
  if (sold.length) add({ kind: "flights", all: sold });
  // Places near by. What stands under the name of each has no names of its
  // own, so it comes as it is, line by line. Pages that sell something look
  // the same, but none of them opens where it is.
  const near = "[role=button]:has(.ZhosBf):has(.oYQBg)";
  const spots = list(search, select(search, near) ? ":is(a[href],[role=button]):has(.ZhosBf):has(.oYQBg)" : near, 6, (one) => {
    const said = noPrototype([], null);
    const rows = apply(many, one, [".oYQBg"]);
    for (let i = 0; i < 4; i++) {
      const row = apply(item, rows, [i]);
      const line = row && joined(parts(row, 256, null, unseen + ",.z3HNkc"), 256);
      if (line) said[said.length] = line;
    }
    const img = select(one, ".uhHOwf img"), whole = photo(img) || thumb(img);
    return { name: read(one, ".ZhosBf", 160), said, picture: whole && whole.length <= 12288 ? whole : undefined };
  });
  if (spots.length) add({ kind: "places", all: spots });
  // What the engine knows to be sold under these words, by itself and unpaid.
  // It inlines the first pictures and keeps the others. All but the name is
  // hidden from a voice, which hears it in one sentence.
  const goods = list(search, "[data-pv-entrypoint]:has(.gkQHve)", 6, (one) => {
    const seen = (selector) => {
      const part = select(one, selector);
      return (part && joined(parts(part, 48, null, unseen), 48)) || undefined;
    };
    const img = select(one, "img.HsbbGb"), source = attribute(img, "data-src") || attribute(img, "src");
    const whole = source.length <= 12288 && apply(test, /^(?:https:|data:image\/(?:jpeg|png|webp);)/, [source]);
    return {
      name: read(one, ".gkQHve", 256), price: seen(".lmQWe"), note: seen(".FG68Ac"),
      rating: seen(".yi40Hd"), raters: seen(".RDApEe"),
      picture: (whole ? source : listed(attribute(img, "id")) || thumb(img, true)) || undefined,
    };
  });
  if (goods.length) add({ kind: "goods", all: goods });
  let panel = find("#rhs .kp-wholepage, #rhs .osrp-blk, #rhs .kp-blk") ||
    oneVisible(find("html"), '#rhs > div:has([data-attrid=title]):has([data-attrid^="kc:/"]),[data-attrid=knowledge_panel]') ||
    oneVisible(search, '[role=region]:has([data-attrid=title]):has([data-attrid^="kc:/"])');
  // On wide pages the name stands above the whole page and the facts beside
  // the results. There is one such name or none.
  const labels = ".w8qArf,dt,[role=rowheader],[data-attrid=label]";
  const page = find("html");
  const titled = oneVisible(page, "[data-attrid=title]");
  if (titled && (!visible(panel) || !oneVisible(panel, "[data-attrid=title]")) &&
      select(page, '#rhs [data-attrid^="kc:/"],[data-attrid^="lab/fact/"],[data-attrid=description]')) panel = page;
  if (visible(panel)) {
    const name = field(oneVisible(panel, '[data-attrid=title]'), 256);
    const offers = select(panel, "[data-attrid=organic_offers_grid]");
    if (visible(offers)) {
      list(offers, "a.hMk97e[href],a[href]:has([itemprop=price])", 12, (offer) => {
        const title = read(offer, ".rYkzq,[itemprop=name]", 256);
        if (!title) return;
        add({
          kind: "product", name: title,
          picture: photo(select(offer, "img:not(.XNo5Ab)")),
          shop: read(offer, ".gUf0b,[itemprop=seller]"), price: read(offer, ".QcEgce .AzSfDe,.QcEgce .HDOUoe,[itemprop=price]", 64),
          url: prop(offer, "href"),
        });
      });
    } else if (name) {
      const under = select(panel, "[data-attrid=subtitle]");
      const rated = select(under, ".Aq14fc,.yi40Hd");
      const said = visible(under) ? parts(under, 512, null, unseen + ",[role=tooltip]") : "";
      let about = "";
      // After how it is rated stands what it is, and then in one word whether
      // it is open.
      lines(said, (line) => {
        if (!rated) about = about ? about + " · " + line : line;
        else if (apply(test, /\s/, [line]) || !apply(test, /^\D+\s\D+$/, [about])) about = line;
      });
      // A shop has all of it in one line.
      const count = rated && field(select(under, "a"), 64);
      for (let i = 0; count && i + count.length < about.length; i++)
        if (apply(cut, about, [i, i + count.length]) === count) {
          about = apply(cut, about, [i + count.length]);
          break;
        }
      const story = parts(select(panel, "[data-attrid=description]"), 2048);
      let told = "";
      lines(story, (line) => { if (line.length > told.length) told = line; });
      const facts = list(panel, '[data-attrid^="kc:/"]:has(' + labels + ")", 20, (fact) => ({
          id: prop(fact, "data-attrid", 128),
          label: read(fact, labels, 96),
          value: read(fact, ".kno-fv,.LrzXr,dd,[role=cell],[data-attrid=value]", 512),
        }));
      list(panel, '[data-attrid^="lab/fact/"]', 8, (fact) => {
        let label = "", value = "";
        lines(parts(fact, 512), (line) => {
          if (label) value += (value && ", ") + line; else label = line;
        });
        if (value && facts.length < 24) facts[facts.length] = noPrototype({
          id: prop(fact, "data-attrid", 128), label, value }, null);
      });
      // Where a shop is and when it is open stands there without names for
      // the parts, so each is known by what it is made of.
      const times = select(panel, ".zloOqf:has([aria-expanded])");
      const week = select(panel, "table.WgFkxc");
      const spot = noPrototype({
        address: (list(panel, '[data-local-attribute="d3adr"] .LrzXr,[data-local-attribute="d3adr"] [data-url]', 4,
          (el) => field(el, 256) && { text: field(el, 256) })[0] || {}).text,
        phone: read(panel, '[data-dtype="d3ph"]', 48),
        now: week ? read(within(week, ".zloOqf"), ".TLou0b", 96) : undefined,
        // Its rows come after the place for them.
        week: !week ? times ? [] : undefined : list(week, "tr", 7, (day) => {
          const first = select(day, "td"), rest = select(day, "td ~ td");
          let name = "", note = "", hours = "";
          lines(parts(first, 96), (line) => { if (name) note = line; else name = line; });
          lines(parts(rest, 128), (line) => {
            if (!hours || apply(test, /\d/, [line])) hours += (hours && ", ") + line;
          });
          if (name && hours) return { name, note: note || undefined, hours };
        }),
      }, null);
      add({
        kind: "panel", name, spot: spot.address || spot.week ? spot : undefined,
        subtitle: about && about.length <= 160 ? about : undefined,
        raters: (rated && field(select(under, "a"), 64)) || undefined,
        text: told.length >= 40 ? told : undefined,
        people: list(panel, '[data-attrid$=":cast"] [role=listitem]', 12, (one) => {
          const said = parts(one, 256, null, unseen);
          let name = "", role = "";
          lines(said, (line) => { if (!name) name = line; else if (!role) role = line; });
          if (name) return { name, role: role || undefined };
        }),
        picture: photo(select(panel, "[data-attrid=image] img")),
        rating: read(panel, "[data-attrid$=':rating'] [aria-label],[itemprop=ratingValue]", 32) ||
          (rated && lines(parts(rated, 32, null, unseen), (line) => line)) || undefined,
        site: href(panel, '[data-attrid$=":website"] a[href],a[aria-label="Website"],a[aria-label="Site Web"],[data-attrid=ShoppingMerchantWebsite] a[href]'),
        facts,
        watch: list(panel, '[data-attrid$=":watch"] a[href],[data-attrid$=":watch_options"] a[href],[data-attrid=VisualDigestWatchAction] a[href]:has([role=listitem])', 8, (a) => ({
          url: prop(a, "href"), service: read(a, ".bclEt", 96) || field(a, 96) || prop(a, "aria-label", 96),
          terms: read(a, ".rsj3fb", 48),
        })),
        profiles: list(panel, '[data-attrid$=":social media presence"] a[href]', 6, (a) => ({
          url: prop(a, "href"), service: field(a, 48),
        })),
      });
    }
  }
  list(search, '.sh-dgr__grid-result,[itemtype$="/Product"]:has([itemprop=price])', 8, (product) => {
    add({
      kind: "product", name: read(product, "h3,[itemprop=name]", 256),
      shop: read(product, ".aULzUe,[itemprop=seller]"), price: read(product, ".a8Pemb,[itemprop=price]", 64),
      url: prop(oneVisible(product, "a[itemprop=url][href]"), "href") || prop(oneVisible(product, "a[href^='https://']"), "href"), picture: photo(select(product, "img")),
    });
  });
  list(search, 'g-video-result a[href],g-video a[href],a.X5OiLe[href],.vt6azd a.zReHs[href]', 8, (a) => {
    const card = within(a, ".vt6azd");
    const url = prop(a, "href");
    if (card && href(card, "a.rIRoqf[href]") !== url) return;
    add({
      kind: "video", title: read(a, "h3,[role=heading],.cHaqb", 512),
      url, picture: photo(select(a, "img")), publisher: read(a, ".VuuXrf,cite,[itemprop=author]"),
      duration: read(a, ".J1mWY,[itemprop=duration],.LoygG", 12),
    });
  });
  list(search, 'a.WlydOe[href],a[href]:has(.MgUUmf):has([role=heading]),g-section-with-header [data-attrid=top_stories] a[href]:has([role=heading]),[itemtype$="/NewsArticle"] a[href]:has([itemprop=headline])', 20, (a) => {
    const mark = select(a, ".MgUUmf img"), image = select(a, ".gpjNTe img") || select(a, "img");
    add({
      kind: "story", title: read(a, "[role=heading],h3,[itemprop=headline]", 512), publisher: read(a, ".CEMjEf,.MgUUmf,[itemprop=publisher]"),
      url: prop(a, "href"), published: read(a, "time,.OSrXXb", 80),
      picture: image && image !== mark ? photo(image) : undefined,
      text: read(a, ".UqSP2b,.GI74Re", 1024),
    });
  });
  // The pictures of the thing itself, at the head of the page. One with a
  // clock on it is a film, and its first frame says nothing.
  const seen = list(find("#rcnt,#main,main"),
    '[data-attrid^="VisualDigest"][data-docid][data-lpage],button[data-clid="local-photo-browser"]:has(img),[data-attrid=image][data-docid]:has(img)', 24, (tile) => {
      if (apply(test, /\d:\d\d/, [parts(tile, 160)])) return;
      const image = select(tile, "img");
      const known = sized(prop(tile, "data-docid", 32)) || {};
      const url = known.url || photo(image);
      if (url) return {
        name: prop(image, "alt", 300), picture: url, width: known.width, height: known.height,
        url: prop(tile, "data-lpage"),
      };
    });
  // A row of small ones from other pages. The way to more of them names each.
  // It is often kept from a voice, so only what it says is read.
  const way = find('#rcnt a[href*="&fir="]'), said = way && attribute(way, "href");
  const more = said && said.length <= 4096 ? said : "";
  const names = /(?:=|%253B)([\w-]{8,24})%252C[\w-]{8,24}%252C_/g;
  for (let one; more && seen.length < 24 && (one = apply(test, names, [more]));) {
    const known = sized(one[1]);
    if (known) seen[seen.length] = noPrototype({
      name: known.title, picture: known.url, width: known.width, height: known.height,
      url: known.page,
    }, null);
  }
  if (seen.length) add({ kind: "pictures", all: seen });
  list(search, ".related-question-pair[data-q]", 8, (el) => {
    add({ kind: "question", question: prop(el, "data-q", 512) });
  });
  if (!rows.length) return "";
  const json = jsonText(rows);
  if (json.length > 131072 || apply(test, /[<>]|-->/, [json])) return "";
  return "<!--answers:" + json + "-->";
}
