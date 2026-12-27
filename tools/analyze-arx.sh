#!/usr/bin/env bash
# 分析 Windows 侧采集回来的 palpa-win-out.zip：
#   ./tools/analyze-arx.sh path/to/palpa-win-out.zip
# 产出：
#   out/arx/<n>_<name>.analyze.json          rea analyze 的完整概览
#   out/arx/decompiled/<n>_<name>.<proc>.json  疑似 dwgInFields/dwgOutFields 的反编译
#   out/arx/summary.tsv                     候选函数清单
set -euo pipefail

ZIP=${1:?用法: tools/analyze-arx.sh path/to/palpa-win-out.zip}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
REA="$ROOT/tools/bin/rea"
OUT="$ROOT/out/arx"
WORK="$OUT/unpacked"

[ -x "$REA" ] || { echo "缺少 $REA（先构建 rea）"; exit 1; }
command -v python3 >/dev/null || { echo "需要 python3"; exit 1; }

rm -rf "$WORK"; mkdir -p "$WORK" "$OUT/decompiled"
unzip -q "$ZIP" -d "$WORK"

SYS=$(find "$WORK" -type d -name sys | head -1)
[ -n "${SYS:-}" ] || { echo "压缩包里没有 sys/ 目录"; exit 1; }

printf 'file\tprocedure\taddress\n' > "$OUT/summary.tsv"

for f in "$SYS"/*; do
  [ -f "$f" ] || continue
  base=$(basename "$f")
  case "${base##*.}" in
    arx|dll) ;;
    *) continue ;;
  esac
  echo "== analyze $base"
  "$REA" analyze "$f" --format json > "$OUT/$base.analyze.json" 2>"$OUT/$base.analyze.err" || {
    echo "   analyze 失败，见 $OUT/$base.analyze.err"; continue; }

  # 从 analyze 输出里找 dwgInFields / dwgOutFields 候选
  python3 - "$OUT/$base.analyze.json" "$OUT/summary.tsv" "$base" <<'PY'
import json, re, sys
path, tsv, base = sys.argv[1], sys.argv[2], sys.argv[3]
text = open(path, encoding='utf-8', errors='replace').read()
seen = set()
rows = []
def walk(node):
    if isinstance(node, dict):
        name = node.get('name') or node.get('symbol') or node.get('procedure')
        addr = node.get('address') or node.get('entry') or node.get('start')
        if isinstance(name, str) and re.search(r'dwg(In|Out)Fields', name):
            key = (name, str(addr))
            if key not in seen:
                seen.add(key); rows.append(key)
        for v in node.values(): walk(v)
    elif isinstance(node, list):
        for v in node: walk(v)
try:
    walk(json.loads(text))
except Exception:
    pass
if not rows:
    for m in re.finditer(r'([A-Za-z0-9_@\$\.\?<>:~-]*dwg(?:In|Out)Fields[A-Za-z0-9_@\$\.\?<>:~-]*)', text):
        name = m.group(1)
        if (name, '') not in seen:
            seen.add((name, '')); rows.append((name, ''))
with open(tsv, 'a', encoding='utf-8') as out:
    for name, addr in rows[:80]:
        out.write(f"{base}\t{name}\t{addr}\n")
print(f"   候选 {len(rows)} 个")
PY
done

# 对每个候选做反编译（上限 40 个，避免一次跑太久）
COUNT=0
while IFS=$'\t' read -r file proc addr; do
  [ "$file" = "file" ] && continue
  [ -z "${proc:-}" ] && continue
  COUNT=$((COUNT+1)); [ "$COUNT" -gt 40 ] && break
  f="$SYS/$file"
  [ -f "$f" ] || continue
  safe=$(echo "$proc" | tr -c 'A-Za-z0-9_.-' '_')
  echo "== decompile $file :: $proc"
  "$REA" decompile "$f" --procedure "$proc" --format json \
      > "$OUT/decompiled/$file.$safe.json" 2>/dev/null || echo "   失败（可能不是函数名或需要符号）"
done < "$OUT/summary.tsv"

echo
echo "完成："
echo "  候选清单  $OUT/summary.tsv"
echo "  反编译    $OUT/decompiled/"
echo "下一步：把这些 json 里的伪代码按 TDb* 类整理成字段表，写进 schema/classes/。"
