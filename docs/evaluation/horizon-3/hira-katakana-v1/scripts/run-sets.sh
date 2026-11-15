#!/bin/zsh
# usage: run-sets.sh BIN OUTDIR [ENV=VAL ...]   -- eval --reader-profiles --context small --frequency jiten
K=/tmp/claude-501/kata; R=<collection>
BIN=$1; OUT=$2; shift 2; mkdir -p $OUT
SD=$R/09-experimental/context-ranking/.venv/lib/python3.12/site-packages/sudachidict_small/resources/system.dic
FQ=$R/docs/datasets/jiten-frequency/jiten-global-2026-10-21.zip
while IFS=$'\t' read -r name store ds; do
  env "$@" $BIN -q eval $K/store/$store $ds --reader-profiles --context $SD --frequency $FQ --output $OUT/$name.json >/dev/null 2>$OUT/$name.err || echo "FAIL $name"
done < $K/work/sets.tsv
