#!/usr/bin/env python3
"""Compare the actual offline HTML planner with a staged native Linux bundle."""
import argparse
import base64
import json
import re
import shutil
import subprocess
import tempfile
import time
from contextlib import closing, contextmanager
from pathlib import Path
from urllib.request import ProxyHandler, build_opener

import websocket


@contextmanager
def chromium(url):
    browser = shutil.which("chromium") or shutil.which("chromium-browser")
    if not browser:
        raise RuntimeError("Chromium is required for the HTML parity replay")
    with tempfile.TemporaryDirectory(prefix="exile-html-parity-", ignore_cleanup_errors=True) as profile:
        proc = subprocess.Popen(
            [browser, "--headless", "--window-size=1440,1000", "--disable-gpu",
             "--remote-debugging-port=0", "--no-first-run",
             "--disable-background-networking", "--user-data-dir=" + profile, "about:blank"],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        try:
            port_file = Path(profile) / "DevToolsActivePort"
            for _ in range(120):
                if port_file.exists():
                    break
                if proc.poll() is not None:
                    raise RuntimeError("Chromium exited before starting the private profile")
                time.sleep(.05)
            port = int(port_file.read_text().splitlines()[0])
            http = build_opener(ProxyHandler({}))
            with http.open(f"http://127.0.0.1:{port}/json", timeout=5) as response:
                target = next(row for row in json.load(response) if row["type"] == "page")
            with closing(websocket.create_connection(target["webSocketDebuggerUrl"], suppress_origin=True, timeout=10)) as ws:
                serial = 0

                def call(method, **params):
                    nonlocal serial
                    serial += 1
                    ws.send(json.dumps({"id": serial, "method": method, "params": params}))
                    while True:
                        msg = json.loads(ws.recv())
                        if msg.get("id") == serial:
                            if "error" in msg:
                                raise RuntimeError(msg["error"])
                            return msg.get("result", {})

                call("Network.enable")
                call("Network.emulateNetworkConditions", offline=True, latency=0,
                     downloadThroughput=0, uploadThroughput=0)
                call("Page.navigate", url=url)
                yield call
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()


def eval_js(call, expression):
    r = call("Runtime.evaluate", expression=expression, returnByValue=True, awaitPromise=True)
    if "exceptionDetails" in r:
        raise RuntimeError(r["exceptionDetails"])
    return r["result"].get("value")


def until(call, expression):
    for _ in range(120):
        if result := eval_js(call, expression):
            return result
        time.sleep(.05)
    raise RuntimeError("HTML did not reach expected state: " + expression)


def shot(call, dst):
    dst.write_bytes(base64.b64decode(call("Page.captureScreenshot", format="png")["data"]))


def read_html(root, out):
    with chromium((root / "DemonMagus_BuildPlanner.html").as_uri() + "?build=demon-magus#overview") as call:
        until(call, "!!window.demonBuild?.current && !document.querySelector('[data-mode=equipped]')?.disabled")
        eval_js(call, """(() => {
            document.querySelector('#nav [data-tab=gear]').click();
            document.querySelector('.gear-modes [data-mode=equipped]').click();
            document.querySelector('.gear-slot[data-slot=off]').scrollIntoView({block:'center'});
        })()""")
        x, y = eval_js(call, """(() => {
            const r = document.querySelector('.gear-slot[data-slot=off]').getBoundingClientRect();
            return [r.left + r.width / 2, r.top + r.height / 2];
        })()""")
        call("Input.dispatchMouseEvent", type="mouseMoved", x=x, y=y)
        read = "document.querySelector('#gear-hover:not([hidden])')"
        hover = until(call, read + "?.innerText.includes('Woe Bane') && " +
                      read + ".innerText")
        bounds = eval_js(call, f"""(() => {{
            const r={read}.getBoundingClientRect();
            return r.left>=0 && r.top>=0 && r.right<=innerWidth && r.bottom<=innerHeight;
        }})()""")
        assert bounds, "HTML comparator tooltip clips"
        shot(call, out / "html-woe-bane-hover.png")
        captured = eval_js(call, """(() => {
            const result = {};
            for (const slot of ['off','amulet','boots','ring2']) {
                document.querySelector('.gear-slot[data-slot='+slot+']').click();
                result[slot] = document.querySelector('.gear-detail .item-tip').innerText;
            }
            return result;
        })()""")
        eval_js(call, """(() => {
            document.querySelector('.gear-modes [data-mode=planned]').click();
            document.querySelector('#nav [data-tab=skills]').click();
            document.querySelector('[data-skill-source=planned-hybrid]').click();
            const lvl=document.querySelector('[data-cs-input=level]');
            lvl.value='90';
            lvl.dispatchEvent(new Event('input',{bubbles:true}));
        })()""")
        planned = until(call, r"""(() => {
            const b=window.demonBuild.current;
            if (b.gear.mode!=='planned' || b.gems.variant!=='planned-hybrid') return null;
            const ent=[...document.querySelectorAll('.sg-main')]
              .find(x=>x.querySelector('b')?.textContent==='Entangle');
            if (!ent?.textContent.includes('Tooltip DPS')) return null;
            ent.click();
            const t=document.querySelector('.skill-panel').textContent;
            return {
              slots: [...document.querySelectorAll('.gear-slot[data-slot]')].map(e=>[e.dataset.slot, e.querySelector(':scope > span').textContent]),
              groups: b.gems.groups,
              stats: Object.fromEntries(['str','dex','int','life','mana','es','fire','cold','lightning','chaos']
                .map(k=>[k, document.querySelector('[data-stat='+k+']')?.textContent])),
              gear: b.gear.items.map(i=>({slot:i.slot,name:i.r.n,rolls:i.rolls.map(([k,v])=>[k,v])})),
              tree: b.tree.nodes.map(n=>String(n.id)).sort(),
              spirit: Number(document.querySelector('[data-stat=spirit]').textContent),
              entangle: ent.textContent.match(/Tooltip DPS ([\d,.]+)/)?.[1],
              mana: t.match(/([\d.]+) Mana\/s at continuous self-cast/)?.[1]
            };
        })()""")
        call("Page.navigate", url=(root / "poe2-data/PoE2_Database.html").as_uri() + "#unique%3A189")
        codex = until(call, """(() => {
            const e=document.querySelector('#detail');
            return e?.querySelector('h2')?.textContent==='Headhunter' && e.innerText;
        })()""")
        shot(call, out / "html-headhunter-codex.png")
        return {"hover": hover, "captured": captured, "planned": planned, "headhunter": codex}


def read_native(bundle):
    by_id = {}
    messages = [
        {"jsonrpc":"2.0", "id":1, "method":"initialize", "params":{
            "protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"Cross-app parity","version":"1"}}},
        {"jsonrpc":"2.0","method":"notifications/initialized"},
    ]

    def add(key, name, arguments):
        i = len(messages) + 1
        by_id[i] = key
        messages.append({"jsonrpc":"2.0","id":i,"method":"tools/call",
                         "params":{"name":name,"arguments":arguments}})

    add("profile", "planned_profile", {})
    for section in ("entangle", "recovery", "requirements", "skill_damage"):
        add(section, "planned_calculations", {"section":section})
    add("headhunter", "catalog_lookup", {"module":"uniques","mode":"id","value":"unique:189","limit":1})
    native = subprocess.run([str(bundle / "bin/demon-planner-mcp")],
        input="".join(json.dumps(x) + "\n" for x in messages), text=True,
        capture_output=True, check=True, timeout=30)
    r = {}
    for line in native.stdout.splitlines():
        obj = json.loads(line)
        if key := by_id.get(obj.get("id")):
            r[key] = obj["result"]["structuredContent"]
    assert set(r) == set(by_id.values()), r.keys()
    return r


def compare(html, native):
    plan = html["planned"]
    profile = native["profile"]
    def gear(rows):
        return {r["slot"]: r["name"] for r in rows}

    h, n = dict(plan["slots"]), gear(profile["equipment"])
    assert h == n and len(h) == 15, f"Gear slots: HTML {h}, native {n}"
    native_by_slot = {r["slot"]: r for r in profile["equipment"]}
    for item in plan["gear"]:
        hrolls = sorted(map(tuple, item["rolls"]), key=repr)
        nrolls = sorted((tuple(r[:2]) for r in native_by_slot[item["slot"]]["stats"]), key=repr)
        assert hrolls == nrolls, (item["slot"], hrolls, nrolls)
    hnodes, nnodes = set(plan["tree"]), {r["id"] for r in profile["tree"]}
    assert hnodes == nnodes and len(hnodes) == 128, (sorted(hnodes-nnodes), sorted(nnodes-hnodes))
    for value, key in [(plan["entangle"], "fissureTooltipDps"), (plan["mana"], "manaPerSecond")]:
        assert value is not None
        actual = native["entangle"]["values"][key]
        assert abs(float(value.replace(",", "")) - actual) < .0051, (key, value, actual)
    recovery = native["recovery"]["values"]
    req = native["requirements"]["values"]
    def groups(rows):
        return {r["id"]: (r["lv"], [(link["id"], link["lv"]) for link in r["links"] if link])
                for r in rows}

    hg, ng = groups(plan["groups"]), groups(profile["skills"])
    assert hg == {key: ng[key] for key in hg} and len(hg) == 8
    native_only = [r["name"] for r in profile["skills"] if r["id"] not in hg]
    assert native_only == ["Summon Infernal Hound"], native_only
    assert plan["spirit"] == recovery["spiritTotal"]
    def parts(v):
        return [int(x.replace(",", "")) for x in re.findall(r"[0-9][0-9,]*", v)]

    def shown(actual):
        return actual[:1] if actual[0] == actual[1] else actual

    for key, actual in zip(("str", "dex", "int"), req["attributes"], strict=True):
        assert parts(plan["stats"][key]) == shown(actual), (key, plan["stats"][key], actual)
    for key, field in (("life", "maximumLife"), ("mana", "maximumMana"), ("es", "maximumEnergyShield")):
        raw = recovery[field]
        actual = [round(x) for x in (raw if isinstance(raw, list) else [raw, raw])]
        assert parts(plan["stats"][key]) == shown(actual), (key, plan["stats"][key], actual)
    for row in req["resistances"]:
        key = row["name"]
        assert parts(plan["stats"][key]) == shown(row["effective"]) + shown(row["cap"]), (key, plan["stats"][key], row)
    for token in ("Woe Bane", "Clasped Sceptre", "167", "67% increased Spirit", "Level 13 Heart of Ice"):
        assert token in html["hover"], token
    assert "rolls not recorded" in html["captured"]["ring2"]
    entry, = native["headhunter"]["entries"]
    assert entry["id"] == "unique:189"
    template, = entry["detail"]["templates"]
    assert template["base"] == "Heavy Belt" and len(template["lines"]) == 7
    html_lines = set(html["headhunter"].splitlines())
    current = entry["detail"]["currentTemplate"]
    assert current["base"] == "Heavy Belt"
    # The resolved variant renders its six game modifiers, not PoB's
    # "Implicits: 2" parser directive. Assert both sources agree exactly.
    modifiers = set(current["implicit"] + current["explicit"])
    assert len(modifiers) == 6 and modifiers == set(template["lines"][1:])
    assert modifiers <= html_lines, (modifiers, html_lines)
    return {
        "equipmentNamesMatched": len(h),
        "exactTypedRollSetsMatched": len(plan["gear"]),
        "allocatedNodeIdsMatched": len(hnodes),
        "skillGroupLinksMatched": len(hg),
        "nativeOnlySkillGroups": native_only,
        "characterFieldsMatched": list(plan["stats"]),
        "entangleTooltipDps": plan["entangle"],
        "entangleManaPerSecond": plan["mana"],
        "plannedSpirit": plan["spirit"],
        "htmlCaptureEvidence": ["Woe Bane hover", "Horror Beads", "Bones of Ullr", "unrecorded ring"],
        "headhunterTemplateLinesMatched": len(template["lines"]),
        "scope": "Bundled plans only. Rendered native UI, alternate captures, and editing require their own interaction checks.",
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--html-root", type=Path, required=True)
    parser.add_argument("--bundle", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    html = read_html(args.html_root.resolve(), args.output)
    native = read_native(args.bundle.resolve())
    (args.output / "html-evidence.json").write_text(json.dumps(html, indent=2) + "\n")
    (args.output / "native-evidence.json").write_text(json.dumps(native, indent=2) + "\n")
    results = compare(html, native)
    (args.output / "results.json").write_text(json.dumps(results, indent=2) + "\n")
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
