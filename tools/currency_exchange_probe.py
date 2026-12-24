#!/usr/bin/env python3
"""GGG Currency Exchange consumer for PoE2 (no-reg batch item 4).

Endpoint (docs, "Currency Exchange — Public API"):
    GET https://web.poecdn.com/api/currency-exchange[/<realm>][/<id>]
  realm = poe2; id = a unix-timestamp hourly code from this endpoint
  (omitted -> first hour of history). Responses are PURELY HISTORICAL
  (hourly digests; no current-hour data). Polling semantics: if the returned
  next_change_id equals the id you passed, you are at the end of the stream —
  wait for the next hourly boundary. Old history entries may be removed later.

Response schema (docs-verbatim):
    next_change_id : uint   (unix timestamp truncated to the hour)
    markets        : array of object
      league         : string
      market_id      : string  (base item ids separated by '|')
      market_pair    : array of string (base item ids)
      volume_traded  : dictionary of uint (keys = market currencies)
      lowest_stock   : dictionary of uint
      highest_stock  : dictionary of uint
      lowest_ratio   : dictionary of uint
      highest_ratio  : dictionary of uint

This tool is the local consumer/schema layer: it validates responses
fail-closed against the documented schema, tolerates the CURRENT empty poe2
state (markets: []), and never fabricates data. Polling cadence is the
operator's job (cron etc.) — run it at hourly boundaries.

Modes:
  --self-test          offline fixture tests (no network); exit 0 when green
  (default)            live fetch (poe2), human summary + optional --json PATH
"""
import argparse
import http.client
import json
import sys
import urllib.request

ENDPOINT = "https://web.poecdn.com/api/currency-exchange/poe2"
USER_AGENT = "ExileLoom-currency-consumer/0.1 (+local tool; no auth)"
MARKET_UINT_DICTS = ("volume_traded", "lowest_stock", "highest_stock", "lowest_ratio", "highest_ratio")


class SchemaError(ValueError):
    pass


def parse_response(doc):
    """Validate + normalize a currency-exchange response. Fail-closed."""
    if not isinstance(doc, dict):
        raise SchemaError("response must be a JSON object")
    nci = doc.get("next_change_id")
    if not isinstance(nci, int) or isinstance(nci, bool) or nci < 0:
        raise SchemaError("next_change_id must be a uint")
    markets = doc.get("markets")
    if not isinstance(markets, list):
        raise SchemaError("markets must be an array")
    out = []
    for i, m in enumerate(markets):
        if not isinstance(m, dict):
            raise SchemaError(f"markets[{i}] must be an object")
        for key in ("league", "market_id"):
            if not isinstance(m.get(key), str):
                raise SchemaError(f"markets[{i}].{key} must be a string")
        pair = m.get("market_pair")
        if not isinstance(pair, list) or not all(isinstance(p, str) for p in pair):
            raise SchemaError(f"markets[{i}].market_pair must be an array of string")
        row = {"league": m["league"], "market_id": m["market_id"], "market_pair": pair}
        for key in MARKET_UINT_DICTS:
            val = m.get(key)
            if not isinstance(val, dict):
                raise SchemaError(f"markets[{i}].{key} must be a dictionary of uint")
            norm = {}
            for cur, v in val.items():
                if not isinstance(v, int) or isinstance(v, bool) or v < 0:
                    raise SchemaError(f"markets[{i}].{key}[{cur}] must be a uint")
                norm[cur] = v
            row[key] = norm
        out.append(row)
    return {"next_change_id": nci, "markets": out}


def summarize(parsed):
    lines = [f"next_change_id: {parsed['next_change_id']}", f"markets: {len(parsed['markets'])}"]
    for m in parsed["markets"][:20]:
        vol = sum(m["volume_traded"].values())
        lines.append(f"  {m['league']}: {m['market_id']} volume_traded={vol}")
    if not parsed["markets"]:
        lines.append("  (empty this hour — poe2 markets were empty at probe time; historical-only endpoint)")
    return "\n".join(lines)


def fetch(realm_path="", timeout=30):
    url = ENDPOINT + (f"/{realm_path}" if realm_path else "")
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT, "Accept": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8"))


def self_test():
    # Fixture A: the ACTUAL current live shape observed 2026-12-24 (empty).
    empty = {"next_change_id": 1733515200, "markets": []}
    parsed = parse_response(empty)
    assert parsed == empty, parsed
    # Fixture B: synthetic (labelled) market row covering every documented field.
    synth = {
        "next_change_id": 1735000000,
        "markets": [{
            "league": "Return of the Ancients",
            "market_id": "Metadata/Items/Currency/CurrencyRerollRare|Metadata/Items/Currency/CurrencyModValues",
            "market_pair": [
                "Metadata/Items/Currency/CurrencyRerollRare",
                "Metadata/Items/Currency/CurrencyModValues",
            ],
            "volume_traded": {"Metadata/Items/Currency/CurrencyRerollRare": 120,
                              "Metadata/Items/Currency/CurrencyModValues": 90},
            "lowest_stock": {"Metadata/Items/Currency/CurrencyRerollRare": 10},
            "highest_stock": {"Metadata/Items/Currency/CurrencyRerollRare": 40},
            "lowest_ratio": {"Metadata/Items/Currency/CurrencyRerollRare": 100},
            "highest_ratio": {"Metadata/Items/Currency/CurrencyRerollRare": 250},
        }],
    }
    parsed = parse_response(synth)
    assert len(parsed["markets"]) == 1
    assert parsed["markets"][0]["league"] == "Return of the Ancients"
    assert sum(parsed["markets"][0]["volume_traded"].values()) == 210
    # Fixture C: malformed responses must fail closed.
    bad_docs = [
        ("not an object", []),
        ("markets not array", {"next_change_id": 1, "markets": {}}),
        ("missing league", {"next_change_id": 1, "markets": [{"market_id": "x", "market_pair": [],
                                                              "volume_traded": {}, "lowest_stock": {},
                                                              "highest_stock": {}, "lowest_ratio": {},
                                                              "highest_ratio": {}}]}),
        ("string uint", {"next_change_id": 1, "markets": [{"league": "L", "market_id": "x", "market_pair": [],
                                                           "volume_traded": {"c": "12"}, "lowest_stock": {},
                                                           "highest_stock": {}, "lowest_ratio": {},
                                                           "highest_ratio": {}}]}),
        ("negative uint", {"next_change_id": -5, "markets": []}),
        ("market_pair not array", {"next_change_id": 1, "markets": [{"league": "L", "market_id": "x",
                                                                     "market_pair": "a|b", "volume_traded": {},
                                                                     "lowest_stock": {}, "highest_stock": {},
                                                                     "lowest_ratio": {}, "highest_ratio": {}}]}),
    ]
    for name, doc in bad_docs:
        try:
            parse_response(doc)
        except SchemaError:
            pass
        else:
            raise AssertionError(f"self-test FAILED: {name} was accepted")
    print("self-test: 3 fixture groups green (empty-live, synthetic-full, 6 malformed rejected)")
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--id", default="", help="hourly unix-timestamp code from a previous response")
    ap.add_argument("--json", default="", help="write the parsed response to this path")
    ap.add_argument("--self-test", action="store_true", help="offline fixture tests; no network")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    try:
        doc = fetch(args.id)
        parsed = parse_response(doc)
    except (SchemaError, json.JSONDecodeError, UnicodeDecodeError) as e:
        print(f"SCHEMA VIOLATION: {e}", file=sys.stderr)
        return 2
    except (OSError, http.client.HTTPException) as e:  # transport failures
        print(f"fetch failed: {e}", file=sys.stderr)
        return 3
    print(summarize(parsed))
    if args.json:
        with open(args.json, "w") as f:
            json.dump(parsed, f, indent=1)
        print(f"written: {args.json}")
    return 0


if __name__ == "__main__":
    sys.exit(main())