#!/usr/bin/env bash
# Replays an old level-less draft with the release binary, never the owner's saves.
set -euo pipefail
out="${1:?}"; launcher="${2:?}"; expected="${3:-after}"
[[ "$expected" == before || "$expected" == after ]]
mkdir -p "$out"
[[ -z "$(ls -A -- "$out")" ]] || { echo "Use a fresh QA directory." >&2; exit 1; }
mkdir -p "$out"/{data,config,cache,state}
export XDG_DATA_HOME="$out/data" XDG_CONFIG_HOME="$out/config" XDG_CACHE_HOME="$out/cache" XDG_STATE_HOME="$out/state"
export GTK_A11Y=none GSK_RENDERER=cairo GDK_BACKEND=x11 GTK_THEME=Breeze-Dark
"${XVFB:-Xvfb}" -displayfd 3 -screen 0 1700x950x24 -nolisten tcp 3>"$out/display" >"$out/xvfb.log" 2>&1 & xv=$!
trap 'kill "$xv" "${app:-}" "${wm:-}" 2>/dev/null || true' EXIT
for i in {1..100}; do test -s "$out/display" && break; sleep .1; done
export DISPLAY=":$(cat "$out/display")"
export XDG_DATA_DIRS="${XDG_DATA_DIRS:+$XDG_DATA_DIRS:}/usr/local/share:/usr/share"
cfg=()
[[ -z "${OPENBOX_CONFIG:-}" ]] || cfg=(--config-file "$OPENBOX_CONFIG")
env LD_LIBRARY_PATH="${OPENBOX_LIBDIR:-}" "${OPENBOX:-openbox}" "${cfg[@]}" >"$out/wm.log" 2>&1 & wm=$!
G_DEBUG=fatal-criticals timeout 35 "$launcher" --smoke >"$out/smoke.log" 2>&1
db="$out/data/demon-magus/builds-v1.sqlite"
test -f "$db"
python3 - "$db" <<'PY'
import json, sqlite3, sys
c = sqlite3.connect(sys.argv[1])
cur=c.execute("INSERT INTO builds(name,class,ascendancy,snapshot,archived,dataset,tree,payload) VALUES(?,?,?,0,0,'1.0.0.4','73854d1d3484e99dac5a4f82f3b6e0ab9ee45c18',NULL)", ("Skill QA", "Shadow", "Assassin"))
i=cur.lastrowid
c.execute("UPDATE preferences SET active=? WHERE id=1",(i,))
data={"schema":1,"level":None,"loadout":{"schema":1,"gear":{},"skills":[
    {"gem":"Metadata/Items/Gem/SkillGemEntangle","level":None,"supports":[
        "Metadata/Items/Gems/SupportGemExplosiveGrowth","Metadata/Items/Gems/SupportGemColdInfusion","Metadata/Items/Gem/SupportGemHeft"]},
    {"gem":"Metadata/Items/Gems/SkillGemBladePlunge","level":None,"supports":[]}]}}
c.execute("INSERT INTO workspace_drafts(build_id,rev,payload) VALUES(?,1,?)",(i,json.dumps(data)))
c.commit()
PY
sqlite3 -readonly "$db" .dump > "$out/before-state"
G_DEBUG=fatal-criticals "$launcher" --page=skills >"$out/app.log" 2>&1 & app=$!
for i in {1..100}; do
  win=$(xdotool search --onlyvisible --name 'Exile Loom.*PoE2 Planner' 2>/dev/null | tail -1 || true)
  test -n "$win" && break
  kill -0 "$app"; sleep .1
done
test -n "$win"
xdotool windowmove "$win" 0 0
xdotool windowsize "$win" 1700 950
sleep 1.4
import -window "$win" "$out/skills.png"
lang="${EXILE_OCR_LANGUAGE:-eng}"
if ! tesseract --list-langs 2>/dev/null | grep -Fxq "$lang"; then
    lang=$(tesseract --list-langs 2>/dev/null | awk 'NR > 1 && $0 != "osd" { print; exit }')
fi
[[ -n "$lang" ]] || { echo 'A Latin-script Tesseract model is required for the packaged visual check.' >&2; exit 1; }
tesseract "$out/skills.png" stdout -l "$lang" 2>/dev/null > "$out/skills.txt"
grep -Eqi 'Entang[ilt]e' "$out/skills.txt"
grep -qi 'Blade Plunge' "$out/skills.txt"
if [[ "$expected" == before ]]; then
    grep -qi 'not recorded' "$out/skills.txt"
    ! grep -qi 'Blood Ground' "$out/skills.txt"
else
    grep -Eqi 'Level 1 ?preview|Base L[vVyY] 1 ?preview' "$out/skills.txt"
    grep -Eqi 'Level 5 ?preview|Base L[vVyY] 5 ?preview' "$out/skills.txt"
    if grep -qi 'SELECTED GEM' "$out/skills.txt"; then
        grep -qi 'tooltip DPS' "$out/skills.txt"
        grep -qi 'Fissure' "$out/skills.txt"
        tesseract "$out/skills.png" stdout -l "$lang" tsv 2>/dev/null > "$out/skills.tsv"
        read -r px py < <(awk -F '\t' '$12 == "Blade" {printf "%d %d\n", $7 + $9/2, $8 + $10/2; exit}' "$out/skills.tsv")
        xdotool mousemove --window "$win" "$px" "$py" click 1
        for i in {1..30}; do
            picker=$(xdotool search --onlyvisible --name 'Edit skill gem|Choose skill gem' 2>/dev/null | tail -1 || true)
            [[ -n "$picker" ]] && break
            sleep .1
        done
        xdotool key Escape
        sleep .7
        import -window "$win" "$out/blade.png"
        tesseract "$out/blade.png" stdout -l "$lang" 2>/dev/null > "$out/blade.txt"
        grep -qi 'Blood Ground' "$out/blade.txt"
        grep -qi '806 Mana' "$out/blade.txt"
        grep -Eqi 'two.handed sword' "$out/blade.txt"
    else
        grep -qi 'Blood Ground' "$out/skills.txt"
        grep -qi '806 Mana' "$out/skills.txt"
    fi
fi
sqlite3 -readonly "$db" .dump > "$out/after-state"
cmp "$out/before-state" "$out/after-state"
printf 'Skill Gems launcher replay (%s) passed; save payload unchanged.\n' "$expected"
