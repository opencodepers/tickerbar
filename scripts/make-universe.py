#!/usr/bin/env python3
"""Build src/universe.rs: the symbol list the search uses with no network.

Sources: the Nasdaq screener (every US-listed stock with its volume), plus the
S&P 500 and the Nasdaq-100 lists from Wikipedia so those names are always
there, plus the crypto, index and FX symbols from src/suggest.rs.

Run it from the project root: python3 scripts/make-universe.py
"""

import json
import re
import urllib.request
from html.parser import HTMLParser
from pathlib import Path

AGENT = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36"
TICKER = re.compile(r"[A-Z]{1,5}([.\-][A-Z]{1,2})?")
# The Nasdaq-100 constituents, so the list holds them even when the page
# markup changes. Names come from the screener.
NDX = """AAPL MSFT NVDA AMZN AVGO META GOOGL GOOG TSLA COST NFLX PEP ADBE AMD CSCO
TMUS QCOM TXN INTU AMAT ISRG BKNG HON AMGN PANW ADP GILD VRTX ADI SBUX MU MDLZ
MELI LRCX REGN PYPL PLTR SNPS CDNS KLAC CRWD MAR ORLY CTAS ASML CHTR MRVL FTNT
AZN TEAM DASH WDAY DXCM ROP NXPI IDXX MCHP ODFL PDD ABNB FANG MNST CPRT ROST
KDP BIIB ON EA EXC CSX PAYX FAST BKR CEG ARM CCEP DDOG GEHC INTC KHC LULU MRNA
PCAR SHW TTD VRSK WBD ZS CINF CSGP TTWO VTRS XEL PAYX SIRI ANSS CDW GFS LIDR"""
TAILS = (
    " Common Stock",
    " Ordinary Shares",
    " American Depositary Shares",
    " Depositary Shares",
    " Class A Common Stock",
    " Class B Common Stock",
    " Class C Common Stock",
    " Common Shares",
    " Common Units",
)


def fetch(url, extra=None):
    headers = {"User-Agent": AGENT, "Accept": "text/html,application/json;q=0.9,*/*;q=0.8"}
    if extra:
        headers.update(extra)
    request = urllib.request.Request(url, headers=headers)
    return urllib.request.urlopen(request, timeout=60).read().decode("utf-8", "replace")


class Tables(HTMLParser):
    """Collect every table row; the caller picks the biggest symbol table."""

    def __init__(self):
        super().__init__()
        self.tables = []
        self.row = None
        self.cell = None
        self.table = None
        self.depth = 0

    def handle_starttag(self, tag, attrs):
        if tag == "table":
            self.depth += 1
            self.table = []
        elif tag == "tr" and self.table is not None:
            self.row = []
        elif tag in ("td", "th") and self.row is not None:
            self.cell = []

    def handle_endtag(self, tag):
        if tag == "table" and self.table is not None:
            self.tables.append(self.table)
            self.table = None
            self.depth = max(0, self.depth - 1)
        elif tag in ("td", "th") and self.cell is not None:
            if self.row is not None:
                self.row.append(re.sub(r"\s+", " ", "".join(self.cell)).strip())
            self.cell = None
        elif tag == "tr" and self.row is not None:
            if self.table is not None:
                self.table.append(self.row)
            self.row = None

    def handle_data(self, data):
        if self.cell is not None:
            self.cell.append(data)


def wiki_list(url):
    parser = Tables()
    parser.feed(fetch(url))
    best = {}
    for table in parser.tables:
        found = {}
        for row in table:
            if len(row) >= 2:
                symbol = row[0].upper()
                if TICKER.fullmatch(symbol):
                    found[symbol] = row[1].strip()
        if len(found) > len(best):
            best = found
    return best


def nasdaq_rows():
    body = fetch(
        "https://api.nasdaq.com/api/screener/stocks?tableonly=true&limit=6000&offset=0&download=true",
        {
            "Accept": "application/json, text/plain, */*",
            "Origin": "https://www.nasdaq.com",
            "Referer": "https://www.nasdaq.com/",
        },
    )
    return json.loads(body)["data"]["rows"]


def volume(row):
    digits = re.sub(r"[^0-9]", "", str(row.get("volume") or "0"))
    return int(digits) if digits else 0


def tidy(name):
    """Drop the share-class boilerplate the screener appends to a name."""
    name = re.sub(r"\s+", " ", name).strip()
    changed = True
    while changed:
        changed = False
        for tail in TAILS:
            if name.endswith(tail):
                name = name[: -len(tail)].strip()
                changed = True
    return name.replace("\\", "/").replace('"', "'")


def kind(name, symbol):
    text = name.lower()
    if symbol in {"BTC-USD", "ETH-USD", "SOL-USD", "DOGE-USD"}:
        return "crypto"
    if symbol.startswith("^"):
        return "index"
    if symbol.endswith("=X"):
        return "fx"
    if any(word in text for word in (" etf", " fund", " trust", " etp", " etn")):
        return "etf"
    return "stock"


def extra_symbols():
    """The crypto, index and FX symbols from the short manual table."""
    text = Path("src/suggest.rs").read_text()
    return re.findall(
        r'symbol: "([^"]+)",\s*\n\s*name: "([^"]+)",\s*\n\s*kind: "([^"]+)"', text
    )


def main():
    rows = [row for row in nasdaq_rows() if TICKER.fullmatch(row["symbol"])]
    sp500 = wiki_list("https://en.wikipedia.org/wiki/List_of_S%26P_500_companies")
    ndx = wiki_list("https://en.wikipedia.org/wiki/Nasdaq-100")
    print(f"nasdaq rows {len(rows)}, s&p 500 {len(sp500)}, nasdaq-100 {len(ndx)}")

    names = {}
    for symbol, name in list(sp500.items()) + list(ndx.items()):
        names[symbol] = tidy(name)
    for row in rows:
        names.setdefault(row["symbol"], tidy(row["name"]))

    top = sorted(rows, key=volume, reverse=True)[:500]
    chosen = set(sp500) | set(ndx) | {row["symbol"] for row in top} | set(NDX.split())
    for symbol, name, _kind in extra_symbols():
        names.setdefault(symbol, name)
        chosen.add(symbol)

    entries = []
    for symbol in sorted(chosen):
        name = names.get(symbol) or symbol
        entries.append((symbol, name, kind(name, symbol)))

    body = "\n".join(
        f'    SymbolMark {{ ticker: "{ticker}", name: "{name}", kind: "{mark}" }},'
        for ticker, name, mark in entries
    )
    text = "\n".join(
        [
            "//! The bundled symbol list: S&P 500, Nasdaq-100 and the 500 most traded",
            "//! US stocks, with a few crypto, index and FX symbols. The search reads",
            "//! this table first, so it answers with no network at all.",
            "//!",
            "//! Generated by `python3 scripts/make-universe.py`. Do not edit by hand.",
            "",
            "/// A symbol, its name, and a short type mark for the row.",
            "pub struct SymbolMark {",
            "    pub ticker: &'static str,",
            "    pub name: &'static str,",
            "    pub kind: &'static str,",
            "}",
            "",
            "/// Every symbol the built-in search knows.",
            "pub static SYMBOLS: &[SymbolMark] = &[",
            body,
            "];",
            "",
        ]
    )
    Path("src/universe.rs").write_text(text)
    print(f"wrote src/universe.rs with {len(entries)} symbols")


if __name__ == "__main__":
    main()
