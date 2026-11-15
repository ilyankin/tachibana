#!/bin/zsh
R=<collection>
SD=$R/09-experimental/context-ranking/.venv/lib/python3.12/site-packages/sudachidict_small/resources/system.dic
FQ=$R/docs/datasets/jiten-frequency/jiten-global-2026-10-21.zip
cd $TMPDIR/gsd
run() { # profile name variant rank
  if [ "$3" = "base" ]; then
    /tmp/claude-501/kata/scan-var $1 /tmp/claude-501/kata/store/kolobok sents.jsonl $FQ $SD tokens > out-$1-$2.jsonl 2> err-$1-$2.txt
  else
    JP_KATA_VARIANT=$3 JP_KATA_RANK=$4 /tmp/claude-501/kata/scan-var $1 /tmp/claude-501/kata/store/kolobok sents.jsonl $FQ $SD tokens > out-$1-$2.jsonl 2> err-$1-$2.txt
  fi
}
export -f run 2>/dev/null
for p in extended contextual; do
  run $p base base 0 &
  run $p V1 V1 0 &
  run $p V2 V2 0 &
  run $p V3-20000 V3 20000 &
  wait
  run $p V3-40000 V3 40000 &
  run $p V4-20000 V4 20000 &
  run $p V5 V5 0 &
  run $p V6-20000 V6 20000 &
  wait
done
echo done > ALLDONE
