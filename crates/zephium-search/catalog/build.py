"""Generate the offline catalog. Only the maintainer runs this script."""

import collections
import csv
import gzip
import hashlib
import json
import re
import struct
import subprocess
import sys
import time
import unicodedata
from pathlib import Path
from urllib.parse import urlsplit

HERE = Path(__file__).resolve().parent
CACHE = HERE.parents[2] / "target/s8"
ENDPOINT = "https://qlever.dev/api/wikidata"
ACTIVE = "https://raw.githubusercontent.com/zakird/crux-top-lists/a0a59c5ec8d35e19975f04c456719b14769698d7/data/global/current.csv.gz"
GROUPS = [
    {
        4830453: "Business",
        783794: "Company",
        6881511: "Enterprise",
        891723: "Public company",
        161726: "Multinational company",
        167037: "Corporation",
        219577: "Holding company",
        17990971: "Public enterprise",
        2089936: "Consulting company",
    },
    {
        22687: "Bank",
        46970: "Airline",
        507619: "Retail chain",
        431289: "Brand",
        786820: "Car manufacturer",
        11315: "Shopping centre",
        484847: "Online shop",
        22645: "Smartphone",
        98924064: "Electronic devices",
        11707: "Restaurant",
    },
    {
        341: "Free software",
        7397: "Software",
        166142: "Application software",
        188860: "Software library",
        271680: "Software framework",
        9143: "Programming language",
        9135: "Operating system",
        1668024: "Online service",
        35127: "Website",
        170584: "Project",
    },
    {
        7889: "Video game",
        210167: "Game developer",
        1137109: "Game publisher",
        5398426: "Television series",
        15416: "Television programme",
        18127: "Record label",
        1762059: "Film production company",
        2085381: "Publishing house",
    },
    {
        11032: "Newspaper",
        1153191: "Online newspaper",
        41298: "Magazine",
        14350: "Radio station",
        1616075: "Television station",
        192283: "News agency",
    },
    {
        875538: "Public university",
        902104: "Private university",
        3918: "University",
        31855: "Research institute",
        1664720: "Institute",
        16519632: "Scientific organisation",
    },
    {
        2659904: "Government organisation",
        327333: "Government agency",
        484652: "International organisation",
        163740: "Nonprofit organisation",
        43229: "Organisation",
        3152824: "Cultural institution",
        33506: "Museum",
        7075: "Library",
    },
]
PREFIX = """PREFIX wdt: <http://www.wikidata.org/prop/direct/>
PREFIX wd: <http://www.wikidata.org/entity/>
PREFIX wikibase: <http://wikiba.se/ontology#>
PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
PREFIX skos: <http://www.w3.org/2004/02/skos/core#>
PREFIX schema: <http://schema.org/>
"""


def fetch(url, path, *args):
    if path.exists():
        return
    time.sleep(5)
    temp = path.with_suffix(".part")
    subprocess.run(
        [
            "curl",
            "-fsSL",
            "--compressed",
            "--retry",
            "2",
            "--retry-delay",
            "65",
            "--max-time",
            "120",
            "--max-filesize",
            "64000000",
            "-A",
            "KnowledgeCatalog/1.0",
            *args,
            url,
            "-o",
            str(temp),
        ],
        check=True,
    )
    if args and (
        not temp.read_bytes().startswith(b"?item\t") or b"!!!!>>" in temp.read_bytes()
    ):
        raise ValueError("Unexpected response")
    temp.replace(path)


def query(body):
    text = PREFIX + body
    path = CACHE / (hashlib.sha256(text.encode()).hexdigest()[:16] + ".tsv")
    fetch(
        ENDPOINT,
        path,
        *(["-G"] if len(text) < 4900 else []),
        "-H",
        "Accept: text/tab-separated-values",
        "--data-urlencode",
        "query=" + text,
    )
    with path.open() as f:
        next(f)
        for line in f:
            yield line.rstrip("\n").split("\t")


def candidates(group, condition="?n>=3"):
    types = " ".join("wd:Q%d" % n for n in group)
    return query(
        """SELECT ?item ?type ?n ?site WHERE {
 VALUES ?type { %s }
 ?item wdt:P31 ?type; wikibase:sitelinks ?n; wdt:P856 ?site.
 FILTER(%s && STRSTARTS(STR(?site),"https://"))
} ORDER BY DESC(?n)"""
        % (types, condition)
    )


def identifier(s):
    return int(s.split("/Q")[-1].rstrip(">"))


def sources(extra=False):
    fetch(ACTIVE, CACHE / "active.gz")
    if (
        hashlib.sha256((CACHE / "active.gz").read_bytes()).hexdigest()
        != "68ea8076febd92a87c13e7d9f66c00d66e35c8c8359b5ab7dfe3d56cd5f82d66"
    ):
        raise ValueError("Origin snapshot changed")
    with gzip.open(CACHE / "active.gz", "rt") as f:
        active = {
            url[8:]: int(rank)
            for url, rank in csv.reader(f)
            if url.startswith("https://")
        }
    entries = {}
    batches = [(g, "?n>=3") for g in GROUPS]
    if extra:
        batches = [(SOFTWARE, "?n>=1"), (GROUPS[0], "?n=2"), (GROUPS[1], "?n=2")]
    for group, condition in batches:
        for item, kind, n, site in candidates(group, condition):
            address = site[1:-1]
            if not re.fullmatch(
                r"https://[a-zA-Z0-9.-]+(?:/[-a-zA-Z0-9._~/]*)?", address
            ):
                continue
            url = urlsplit(address)
            host = url.hostname
            if (
                host not in active
                or len(address) > 96
                or len(url.path.strip("/").split("/")) > 3
            ):
                continue
            key = identifier(item)
            # Prefer a home address, then the most visited origin.
            score = (url.path not in ("", "/"), active[host], len(address), address)
            if key not in entries or entries[key][0] > score:
                entries[key] = (
                    score,
                    int(n),
                    group[identifier(kind)],
                    address[8:].rstrip("/"),
                )
        print("Active origins matched", len(entries), flush=True)
    return entries


def details(keys):
    ids = " ".join("wd:Q%d" % n for n in keys)
    return query(
        """SELECT ?item ?prop ?value WHERE {
 VALUES ?item { %s }
 FILTER (?prop IN (rdfs:label,skos:altLabel,schema:description,wdt:P31,wdt:P452,wdt:P576,wdt:P582,wdt:P2037,wdt:P2397,wdt:P2002,wdt:P2003,wdt:P4264,wdt:P9078,wdt:P3984))
 ?item ?prop ?value.
 FILTER(LANG(?value) IN ("en","pl","es","fr","de","") || isIRI(?value))
}"""
        % ids
    )


def enriched(entries):
    ids = sorted(entries, key=lambda i: (-entries[i][1], i))
    size = 1300
    for start in range(0, len(ids), size):
        batch = ids[start : start + size]
        print("Reading", start, len(batch), flush=True)
        for row in details(batch):
            yield row


# Additional, more specific software types. Keep their queries independent so
# a refresh of this group does not invalidate cached responses for all sectors.
SOFTWARE = {
    6368: "Web browser",
    218616: "Proprietary software",
    7247856: "Productivity software",
    2034224: "Personal knowledge management",
    56277524: "Personal knowledge base",
    65966993: "Hypertext system",
    35127: "Website",
    1668024: "Online service",
    341: "Free software",
    188860: "Software library",
    271680: "Software framework",
    9143: "Programming language",
    7397: "Software",
    166142: "Application software",
    9135: "Operating system",
}
ACCOUNTS = {
    "P2037": "g",
    "P2397": "y",
    "P2002": "x",
    "P2003": "i",
    "P4264": "l",
    "P9078": "d",
    "P3984": "r",
}
BAD = re.compile(
    r"porn|shadow library|annas-archive|libgen|z-library|sci-hub|123movies|xnxx|yts.mx|adult (?:entertainment|film|content|industry|website)|erotic|explicit content|sex (?:work|industry|toy)|webcam model|escort service|brothel|hentai|onlyfans|xvideos|xhamster|redtube|xxx|nsfw|gambl|casino|lotter[yie]|sportsbook|betting|bookmaker|poker|bet365|bwin|paddy power|jackpot|bingo|sports? bet|warez|pirac[yie]|pirate bay|torrent|cracked software|file.sharing|link short|url short|url redirec|personal (?:blog|web)|malware|defunct|discontinued|out of business|dissolved|no longer (?:active|operating)|shut down|former (?:company|website|business|university|bank)|fan site|fansite|phishing",
    re.IGNORECASE,
)
BLOCKED = set(
    [
        "bit.ly",
        "tinyurl.com",
        "t.co",
        "goo.gl",
        "ow.ly",
        "is.gd",
        "rb.gy",
        "linktr.ee",
        "shorturl.at",
        "t.me",
        "facebook.com",
        "instagram.com",
        "discord.gg",
        "linkedin.com",
        "twitter.com",
        "x.com",
        "onlyfans.com",
        "pinterest.com",
        "youtube.com",
        "youtu.be",
        "tumblr.com",
        "blogspot.com",
        "googleusercontent.com",
        "wikipedia.org",
        "wikidata.org",
        "fandom.com",
        "archive.org",
        "wordpress.com",
        "github.io",
        "wixsite.com",
        "weebly.com",
        "medium.com",
        "patreon.com",
        "sites.google.com",
        "tiktok.com",
        "reddit.com",
        "imdb.com",
        "apps.apple.com",
        "play.google.com",
        "sourceforge.net",
        "itch.io",
    ]
)


def fold(s):
    return "".join(c for c in s.lower() if c.isalnum())


def valid(s):
    return (
        2 <= len(s) <= 70
        and s[0].isalnum()
        and len(fold(s)) >= 2
        and not s.isdigit()
        and all(unicodedata.category(c)[0] != "C" and c not in "\\<>@/#|=" for c in s)
    )


# General P31 classes can describe the owner instead of the product.
KINDS = {
    62513347: "Game subscription service",
    478214: "Electric vehicle manufacturer",
    54078: "Home furnishings retailer",
    328840: "Payment card network",
    96186334: "Interface design software",
    7624104: "Online payment platform",
    16639197: "Software development platform",
    136570: "Online fashion retailer",
    58014: "Polish online marketplace",
    7202998: "Polish mobile network",
    1477063: "Television channel",
}


def assemble(entries):
    data = collections.defaultdict(lambda: collections.defaultdict(set))
    for item, prop, value in enriched(entries):
        k = identifier(item)
        field = re.split(r"[/#]", prop[:-1])[-1]
        if field in ("P576", "P582"):
            data[k][field].add(value)
        elif value.startswith("<"):
            data[k][field].add(value[1:-1].split("/")[-1])
        elif value.startswith('"'):
            text, tag = value[1:].rsplit('"', 1)
            if tag in ("", "@en", "@pl", "@fr", "@de", "@es"):
                data[k][field + tag].add(" ".join(text.split()))
    for key, (origin, n, kind, address) in entries.items():
        # This international root is already shipped and reviewed in sites.rs.
        if key == 312 and address.startswith("www.apple.com/"):
            address = "www.apple.com"
        if re.fullmatch(r"[^/]+/[a-z]{2}(?:[-_][a-z]{2})?", address, re.IGNORECASE):
            continue
        fields = data[key]
        host = address.split("/")[0]
        labels = host.split(".")
        if origin is not None and any(
            ".".join(labels[i:]) in BLOCKED for i in range(len(labels))
        ):
            continue
        if host == "github.com" and key != 364 and address.count("/") != 2:
            continue

        if (
            not re.fullmatch(r"(?:[a-z0-9][a-z0-9-]*\.)+[a-z]{2,24}", host)
            or "xn--" in host
            or ".." in address
        ):
            continue
        if (
            fields["P576"]
            or (
                fields["P582"]
                and kind not in ("Television series", "Television programme")
            )
            or fields["P31"]
            & {"Q5", "Q14001", "Q641523", "Q133215", "Q1886349", "Q1100632", "Q130062"}
        ):
            continue
        if BAD.search(address + " " + " ".join(s for v in fields.values() for s in v)):
            continue
        # Never substitute a third language when the English label is missing.
        english = sorted(s for s in fields["label@en"] if valid(s))
        if not english:
            continue
        name = "Apple" if key == 312 else english[0]
        labels = [name] + [
            s
            for locale in ("pl", "de", "fr", "es")
            for s in sorted(fields["label@" + locale])
            if valid(s)
        ]
        category = kind
        desc = min(fields["description@en"], default="")
        # Prefer specific short descriptions. An identifying noun phrase often
        # precedes a longer description of the location or owner.
        desc = re.split(
            r" (?:based in|based on|located in|headquartered in|owned by|founded in|established in|that is) |, ",
            desc,
        )[0]
        if (
            origin is not None
            and desc
            and 2 <= len(desc.split()) <= 4
            and len(desc) <= 40
            and valid(desc)
        ):
            kind = desc[0].upper() + desc[1:]
        kind = KINDS.get(key, kind)
        aliases = []
        seen = {fold(name)}
        for alias in labels[1:] + sorted(
            {
                s
                for field in fields
                if field.startswith("altLabel@")
                for s in fields[field]
            },
            key=lambda s: (len(s), s),
        ):
            if (
                not valid(alias)
                or len(alias) > 52
                or fold(alias) in seen
                or len(fold(alias)) < 3
            ):
                continue
            if alias not in labels and not (
                fold(alias) in fold(name)
                or fold(name) in fold(alias)
                or alias.isupper()
            ):
                continue
            aliases.append(alias)
            seen.add(fold(alias))
            if len(aliases) == (2 if n >= 10 else 1):
                break
        profiles = []
        for p, code in ACCOUNTS.items():
            handles = fields[p]
            if len(handles) != 1:
                continue
            handle = next(iter(handles))
            if not re.fullmatch(r"[a-zA-Z0-9_][a-zA-Z0-9._-]{0,62}", handle):
                continue
            if code == "y" and not re.fullmatch("UC[-_a-zA-Z0-9]{22}", handle):
                continue
            profiles.append(code + handle)
        yield (-n, key, name, address, kind, profiles, aliases, category)


LIMIT = 2 * 1024 * 1024


# Two bits per country, in this order. CrUX publishes buckets, never a
# precise order within a bucket. Check the entire first bucket in each country.
COUNTRIES = {
    "pl": "b0a621e4ddd6a536486d7b0061a2841f3eab9d24e77dd15cbf259992ab5e8846",
    "de": "923174a9b80d4b49394dc74cc71a4e97a524193aa1235424db19034e93e5df97",
    "gb": "ad7fbbc262cb161eebd77d2c9aa4ff91ac406c582f1ced5844fc8dc535f7e5c6",
    "us": "6aacc92148be4c4fea484a67d4f2fe2a4824efeb2e01bb307e45c1c0786c8f1f",
    "fr": "3b4a666844575027e620e1955cc3e4cabd6f984909ade9c7cc9ea19633ad2b58",
    "es": "4cf53688d92dd57705d06bb1185b129199b5fe9bae0c341b9a93baebb863b0bc",
    "it": "88e232109fa20f0605db9afec10802a00e6ab7ddd2b0c91748b879a721220535",
    "ua": "5ffa50fa0b35196eae364a8e0f7ed7aeba7e1ea1f59b76f7e58cf52fd8928b6a",
}
COUNTRY_URL = ACTIVE.split("global/")[0] + "country/{}/202611.csv.gz"


def ranks():
    def read(path, limit):
        with gzip.open(path, "rt") as file:
            rows = csv.reader(file)
            next(rows)
            result = {}
            for origin, rank in rows:
                if int(rank) > limit:
                    break
                if origin.startswith("https://"):
                    result.setdefault(origin[8:].removeprefix("www."), int(rank))
            return result

    local = {}
    for country, digest in COUNTRIES.items():
        path = CACHE.parent / "s9" / (country + ".gz")
        path.parent.mkdir(parents=True, exist_ok=True)
        fetch(COUNTRY_URL.format(country), path)
        if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError("Changed traffic data")
        local[country] = read(path, 10000)
    return read(CACHE / "active.gz", 1000000), local


def ranked(rows, traffic, countries):
    # The additions are reviewed destinations, not generated from host labels.
    # * established Return targets, + widely known tools, . regional sites,
    # ~ local favorites, - secondary namesakes shown only in full.
    homes = {}
    for line in (HERE / "everyday.tsv").read_text().splitlines():
        flag, name, address, kind, *aliases = line.split("\t")
        if (
            flag not in ("*", "+", ".", "-", "~")
            or BAD.search(address + " " + name)
            or address.removeprefix("www.") in homes
        ):
            raise ValueError("Check everyday destinations")
        homes[address.removeprefix("www.")] = (flag, name, address, kind, aliases)
    primary = {v[1] for v in homes.values() if v[0] == "*"}
    for i, host in enumerate(homes):
        rows.append((0, -i - 1, "", host, "", [], [], ""))
    used = set()
    for n, key, name, address, kind, profiles, aliases, category in sorted(rows):
        home = address.removeprefix("www.")
        flag = ""
        if home not in homes and -n < 3:
            continue
        if home in homes:
            if home in used:
                continue
            used.add(home)
            flag, title, address, kind, extra = homes[home]
            aliases = [
                a
                for a in dict.fromkeys(extra + [name] + aliases)
                if a and a.lower() != title.lower()
            ][:3]
            name = title
        host = home.split("/")[0]
        band = traffic.get(host)
        reach = {
            1000: 48,
            5000: 38,
            10000: 32,
            50000: 23,
            100000: 17,
            500000: 9,
            1000000: 5,
        }.get(band, 0)
        local = sum(
            {1000: 3, 5000: 2, 10000: 1}.get(t.get(host), 0) << (2 * i)
            for i, t in enumerate(countries.values())
        )
        # Traffic to a shared host says little about a show or a game on it.
        if "/" in home and not flag:
            reach = local = 0
        use = 0
        if flag or re.search(
            "software|language|website|bank|service|store|shop|newspaper|browser|airline|library|framework|platform|distribution|operating system|search engine",
            category,
            re.I,
        ):
            use = 19
        if category in (
            "Television series",
            "Television programme",
            "Television station",
            "Magazine",
        ):
            use = -35
        score = max(1, reach + use + min(-n, 100) // 5)
        if not flag and name in primary:
            score = 1
            local = 0
        if flag == "*":
            score = max(score, 94 if " " not in name else 80) | 128
        elif flag == "+":
            score = max(score, 78)
        elif flag == ".":
            score = min(max(score, 42), 54)
        elif flag == "~":
            score = 74
        elif flag == "-":
            score = 0
        # A local domain can distinguish a regional branch from a global brand.
        suffix = host.rsplit(".", 1)[-1]
        market = next(
            (
                i + 1
                for i, c in enumerate(countries)
                if c == ("gb" if suffix == "uk" else suffix)
            ),
            0,
        )
        yield (n, key, name, address, kind, profiles, aliases, score, local, market)


def coverage(rows, countries):
    roots = {r[3].removeprefix("www.") for r in rows if "/" not in r[3]}
    return {
        c: {"https_hosts": len(top), "covered": len(top & roots)}
        for c, t in countries.items()
        if (top := {h for h, r in t.items() if r == 1000})
    }


def pack(rows):
    # One read-only block. Each record starts with kind, sitelinks, priority,
    # eight two-bit country ranks and a one-based local market ID.
    buf = bytearray()
    kinds = {}
    index = []
    names = set()
    counts = collections.Counter()

    def string(s):
        at = len(buf)
        buf.extend(s.encode() + b"\0")
        return at

    selected = []
    for row in sorted(
        rows, key=lambda r: (r[1] >= 0 and not r[8] and r[7] < 60, r[0], r[1])
    ):
        n, key, name, address, kind, profiles, aliases, score, local, market = row
        pair = (name.lower(), address.removeprefix("www."))
        if pair in names:
            continue
        names.add(pair)
        if kind not in kinds:
            kinds[kind] = string(kind)
        keys = [name.lower()] + [a.lower() for a in aliases]
        cost = (
            4
            + 8 * len(index)
            + len(buf)
            + sum(len(k.encode()) + 9 for k in keys)
            + len(name.encode())
            + len(address)
            + len(" ".join(profiles))
            + 14
        )
        if cost > LIMIT - 64:
            break
        at = len(buf)
        buf.extend(struct.pack("<IHBHB", kinds[kind], -n, score, local, market))
        string(name)
        string(address)
        string(" ".join(profiles))
        # Mark aliases and distinguish short names like Firefox, which
        # are also whole words in the main label (Mozilla Firefox).
        for i, k in enumerate(keys):
            tag = 0 if i == 0 else (3 if k in keys[0].split() else 2)
            index.append((k, at, string(k) | (tag << 30)))
        counts["entries"] += 1
        counts["aliases"] += len(aliases)
        counts["accounts"] += len(profiles)
        selected.append(row)
    result = (
        struct.pack("<I", len(index))
        + b"".join(struct.pack("<II", ptr, record) for _, record, ptr in sorted(index))
        + buf
    )
    assert len(result) <= LIMIT
    return result, dict(counts), selected


def reviewed():
    # Allow only the reviewed (item, address) pairs, even for an exact name.
    labels = " ".join(
        '"' + s + '"@en' for s in (HERE / "names.txt").read_text().splitlines()
    )
    body = (
        """SELECT ?item ?name ?site ?n ?description WHERE {
 VALUES ?name { %s }
 ?item rdfs:label ?name; wdt:P856 ?site; wikibase:sitelinks ?n; schema:description ?description.
 FILTER (LANG(?description)="en" && STRSTARTS(STR(?site),"https://"))
}"""
        % labels
    )
    allow = {}
    for line in (HERE / "reviewed.tsv").read_text().splitlines():
        key, address, kind = line.split("\t")
        allow[(int(key), address)] = kind
    found = {}
    for item, _, site, n, _ in query(body):
        key = identifier(item)
        address = site[9:-1].rstrip("/")
        if (key, address) in allow:
            found[key] = (None, int(n), allow[(key, address)], address)
    if len(found) != len(allow):
        raise ValueError("Recheck changed P856 addresses")
    return found


DESCRIPTION = {
    "source": "Wikidata, P856, labels, aliases and account identifiers",
    "license": "CC0-1.0",
    "license_url": "https://www.wikidata.org/wiki/Wikidata:Licensing",
    "endpoint": ENDPOINT,
    "active_origins": ACTIVE,
    "traffic": {
        "source": "Chrome UX Report by Google, November 2026, cached by Zakir Durumeric",
        "country_origins": COUNTRY_URL,
        "license": "CC-BY-4.0",
        "license_url": "https://creativecommons.org/licenses/by/4.0/",
        "attribution": "https://developer.chrome.com/docs/crux/methodology#license",
        "changes": "HTTPS origins grouped by www and rank band, combined with site categories and sitelinks",
    },
    "everyday_sha256": hashlib.sha256((HERE / "everyday.tsv").read_bytes()).hexdigest(),
    "additional_sites": "Zephium reviewed home addresses in everyday.tsv, MPL-2.0",
}


def exclusions():
    excluded = set()
    # Local exclusion filters only. No rules from these lists are distributed.
    for category in ("nsfw", "gambling", "urlshortener"):
        path = CACHE / (category + ".txt")
        fetch(
            "https://raw.githubusercontent.com/hagezi/dns-blocklists/3baaae1956b5d7520ce922def6c3485a6a3d9c13/wildcard/"
            + category
            + "-onlydomains.txt",
            path,
        )
        with path.open() as f:
            excluded.update(s.strip() for s in f if not s.startswith("#"))
    return excluded


def generate():
    CACHE.mkdir(parents=True, exist_ok=True)
    excluded = exclusions()
    BLOCKED.update(excluded)
    main = sources()
    extra = {k: v for k, v in sources(True).items() if k not in main}
    rows = list(assemble(main)) + list(assemble(extra))
    curated = list(assemble(reviewed()))
    ids = {row[1] for row in curated}
    rows = [row for row in rows if row[1] not in ids] + curated
    traffic, countries = ranks()
    payload, stats, selected = pack(ranked(rows, traffic, countries))
    stats["coverage"] = coverage(selected, countries)
    for row in selected:
        parts = row[3].split("/")[0].split(".")
        if any(".".join(parts[i:]) in excluded for i in range(len(parts))):
            raise ValueError(f"Excluded address for {row[2]}")

    print(len(rows), stats, len(payload))
    if stats["entries"] < 15000:
        raise ValueError("Incomplete catalog")
    (CACHE / "review.json").write_text(json.dumps(selected, ensure_ascii=False))
    (HERE / "sites.bin").write_bytes(payload)
    (HERE / "sources.json").write_text(
        json.dumps(
            {
                "date": time.strftime("%Y-%m-%d", time.gmtime()),
                **DESCRIPTION,
                "bytes": len(payload),
                "sha256": hashlib.sha256(payload).hexdigest(),
                **stats,
            },
            indent=2,
        )
        + "\n"
    )


def check():
    data = (HERE / "sites.bin").read_bytes()
    meta = json.loads((HERE / "sources.json").read_text())
    if not (
        all(meta[k] == v for k, v in DESCRIPTION.items())
        and time.strptime(meta["date"], "%Y-%m-%d")
        and meta["sha256"] == hashlib.sha256(data).hexdigest()
        and meta["bytes"] == len(data) <= LIMIT
    ):
        raise ValueError("Catalog source or digest mismatch")
    (count,) = struct.unpack_from("<I", data)
    block = data[4 + 8 * count :]

    def read(at):
        return block[at : block.index(b"\0", at)].decode()

    counts = collections.Counter()
    records = set()
    aliases = set()
    previous = ""
    for i in range(count):
        ptr, record = struct.unpack_from("<II", data, 4 + 8 * i)
        word = read(ptr & 0x3FFFFFFF)
        if (
            not word
            or word < previous
            or ptr >> 30 == 1
            or block[record + 9] > len(COUNTRIES)
        ):
            raise ValueError("Index out of order")
        previous = word
        if ptr >> 31:
            aliases.add(record)
            counts["aliases"] += 1
            continue
        (kind,) = struct.unpack_from("<I", block, record)
        name, address, profiles = block[record + 10 : record + 1024].split(b"\0", 3)[:3]
        if (
            name.decode().lower() != word
            or not re.fullmatch(rb"[a-z0-9.-]+(?:/[-a-zA-Z0-9._~/]*)?", address)
            or not read(kind)
            or record in records
        ):
            raise ValueError("Broken record")
        records.add(record)
        counts["entries"] += 1
        counts["accounts"] += len(profiles.split())
    if (
        not aliases.issubset(records)
        or not all(meta[k] == v for k, v in counts.items())
        or not 15000 <= len(records) <= 30000
        or list(meta["coverage"]) != list(COUNTRIES)
        or any(
            not 200 <= c["covered"] <= c["https_hosts"] <= 1000
            for c in meta["coverage"].values()
        )
    ):
        raise ValueError("Catalog totals changed")
    print(dict(counts), len(data), "bytes")


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        check()
    elif sys.argv[1:] == []:
        generate()
        check()
    else:
        raise SystemExit("use --check to verify the shipped file offline")
