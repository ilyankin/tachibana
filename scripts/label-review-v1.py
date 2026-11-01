#!/usr/bin/env python3
"""Model labels for the 60 review-v1 fragments, written into a copy of the queue.

The labels were chosen from the fragment text and neighbouring utterances only. No engine output, dictionary
entry, ranking order or frequency was consulted. They are NOT human review: `reviewer` names the model, the
status stays `pending`, and `label_source` is `model`, so no tool can mistake them for verified gold.

Each row gives an anchor, a unique substring of `source_text` where `|` marks the tapped character; the tap is
the byte offset of that character. Each accepted span is a surface string; the occurrence that contains the tap
is converted to a UTF-8 byte range. Spans may start before the tap (a compound that contains it).

Rule for accepted answers: accept every span a competent reader would find a useful lookup result at the tap,
including compounds and prefixes that exist as words and agree with the context. Reject spans that cross a
clear syntactic boundary. Lemmas are headword forms (kanji and kana variants listed together); readings are
hiragana.
"""

import argparse
import json
import re
import sys
from pathlib import Path

HIRAGANA = re.compile(r"^[ぁ-ゖー]+$")
REVIEWER = "claude-sonnet-5-5: model labels, not human review"

# id, anchor, accepted span surfaces, lemmas, readings, note
LABELS = [
    ("asdc:117:13", "禁煙・喫煙|ルームのご", ["ルーム", "喫煙ルーム"], ["ルーム", "喫煙ルーム"], ["るーむ", "きつえんるーむ"],
     "禁煙・喫煙 coordinates before ルーム; both readings are useful to a learner"),
    ("asdc:158:15", "|エキストラベッド", ["エキストラベッド", "エキストラ"], ["エキストラベッド", "エキストラ"],
     ["えきすとらべっど", "えきすとら"], ""),
    ("asdc:180:11", "|ダブルの方", ["ダブル"], ["ダブル"], ["だぶる"], ""),
    ("asdc:155:4", "ような|リーズナブル", ["リーズナブル"], ["リーズナブル"], ["りーずなぶる"], ""),
    ("asdc:210:11", "|シングルベッドの部屋ですね", ["シングルベッド", "シングル"], ["シングルベッド", "シングル"],
     ["しんぐるべっど", "しんぐる"], ""),
    ("asdc:146:14", "感じの|バイキング形式", ["バイキング"], ["バイキング"], ["ばいきんぐ"], ""),
    ("asdc:123:24", "向け|メニューがある", ["メニュー"], ["メニュー"], ["めにゅー"], ""),
    ("asdc:003:10", "琵琶湖の|レイクビュー", ["レイクビュー", "レイク"], ["レイクビュー", "レイク"], ["れいくびゅー", "れいく"], ""),
    ("asdc:089:17", "付いた|プランをお", ["プラン"], ["プラン"], ["ぷらん"], ""),
    ("asdc:040:17", "\n|スタッフが英語", ["スタッフ"], ["スタッフ"], ["すたっふ"], ""),
    ("asdc:020:11", "それでは|ツインルームを", ["ツインルーム", "ツイン"], ["ツインルーム", "ツイン"], ["ついんるーむ", "ついん"], ""),
    ("asdc:007:10", "ぜひ|オーシャンビューで", ["オーシャンビュー", "オーシャン"], ["オーシャンビュー", "オーシャン"],
     ["おーしゃんびゅー", "おーしゃん"], ""),
    ("asdc:029:2", "便利な|シティホテル", ["シティホテル", "シティ"], ["シティホテル", "シティ"], ["してぃほてる", "してぃ"], ""),
    ("asdc:072:18", "夕食では|メニューは", ["メニュー"], ["メニュー"], ["めにゅー"], ""),
    ("asdc:042:15", "越前|ガニのシーズン", ["ガニ", "越前ガニ"], ["ガニ", "カニ", "蟹", "越前ガニ"], ["がに", "かに", "えちぜんがに"],
     "rendaku form of カニ; also a product name, so the whole 越前ガニ is accepted"),
    ("asdc:030:14", "ご滞在できる|トリプルルームの", ["トリプルルーム", "トリプル"], ["トリプルルーム", "トリプル"],
     ["とりぷるるーむ", "とりぷる"], ""),
    ("asdc:087:13", "\n|ランドリーサービス付き", ["ランドリーサービス", "ランドリー"],
     ["ランドリーサービス", "ランドリー"], ["らんどりーさーびす", "らんどりー"], ""),
    ("asdc:105:8", "電車の|アクセスは近い", ["アクセス"], ["アクセス"], ["あくせす"], ""),
    ("asdc:084:5", "それでは、|バリアフリー対応", ["バリアフリー"], ["バリアフリー"], ["ばりあふりー"], ""),
    ("asdc:086:14", "|バーベキューができる", ["バーベキュー"], ["バーベキュー"], ["ばーべきゅー"], ""),
    ("asdc:147:11", "高速|バスも宿泊費", ["バス", "高速バス"], ["バス", "高速バス"], ["ばす", "こうそくばす"], ""),
    ("asdc:101:9", "行きの|バスが出る", ["バス"], ["バス"], ["ばす"], ""),
    ("asdc:177:17", "貸出|サービスがある", ["サービス"], ["サービス"], ["さーびす"], ""),
    ("asdc:058:13", "レイト|チェックアウトプランを", ["チェックアウト"], ["チェックアウト"], ["ちぇっくあうと"],
     "tap inside a katakana compound, not at its start"),
    ("asdc:027:9", "お宿の|タイプは", ["タイプ"], ["タイプ"], ["たいぷ"], ""),
    ("asdc:012:18", "結婚記念日の|サプライズ演出", ["サプライズ"], ["サプライズ"], ["さぷらいず"], ""),
    ("asdc:041:22", "ですね。|プリンターは", ["プリンター"], ["プリンター", "プリンタ"], ["ぷりんたー", "ぷりんた"], ""),
    ("asdc:175:2", "思っているので、|アクセスの良い", ["アクセス"], ["アクセス"], ["あくせす"], ""),
    ("asdc:002:14", "ます。|バイキングではなくて",
     ["バイキング"], ["バイキング"], ["ばいきんぐ"], ""),
    ("asdc:013:9", "例えば徳島ですと、海がございますので、|オーシャンビューのお部屋",
     ["オーシャンビュー", "オーシャン"], ["オーシャンビュー", "オーシャン"], ["おーしゃんびゅー", "おーしゃん"], ""),
    ("asdc:116:8", "もあると|なお嬉しい", ["なお"], ["なお", "尚"], ["なお"], "hiragana word right after the particle と"),
    ("asdc:009:7", "はい、|道後温泉の周辺", ["道後温泉", "道後"], ["道後温泉", "道後"], ["どうごおんせん", "どうご"], "place name"),
    ("asdc:004:2", "仙台に|行こうと", ["行こう"], ["行く"], ["いく", "ゆく"], "volitional form"),
    ("asdc:189:4", "泊の|予定です", ["予定"], ["予定"], ["よてい"], ""),
    ("asdc:106:4", "大人1名、|子ども3名", ["子ども"], ["子ども", "子供"], ["こども"], ""),
    ("asdc:115:6", "|愛知県に行こう", ["愛知県", "愛知"], ["愛知県", "愛知"], ["あいちけん", "あいち"], "place name"),
    ("asdc:165:8", "子どもが|添い寝になる", ["添い寝"], ["添い寝", "添寝"], ["そいね"], ""),
    ("asdc:203:4", "現地の|名店で", ["名店"], ["名店"], ["めいてん"], ""),
    ("asdc:022:15", "かしこまりました。それでは、|初詣ができる", ["初詣"], ["初詣", "初詣で"], ["はつもうで"], ""),
    ("asdc:103:27", "ありがとうございます。|ほかにご希望", ["ほか", "ほかに"], ["他", "ほか", "他に"], ["ほか", "ほかに"],
     "hiragana word after punctuation"),
    ("asdc:085:16", "1泊で|おねがいします", ["おねがい", "おねがいします"], ["お願い", "お願いします"], ["おねがい", "おねがいします"],
     "hiragana word right after the particle で"),
    ("asdc:193:8", "あと|出来れば子供達", ["出来れ", "出来れば"], ["出来る", "出来れば"], ["できる", "できれば"], "conditional form"),
    ("asdc:131:5", "お宿の方は|市街地に近く", ["市街地"], ["市街地"], ["しがいち"], ""),
    ("asdc:201:12", "ありません。|よろしくお願いします", ["よろしく", "よろしくお願いします"],
     ["宜しく", "よろしく", "よろしくお願いします"], ["よろしく", "よろしくおねがいします"], ""),
    ("asdc:129:15", "かしこまりました。|駐車場がある", ["駐車場", "駐車"], ["駐車場", "駐車"], ["ちゅうしゃじょう", "ちゅうしゃ"], ""),
    ("asdc:124:19", "では、|温泉付きの", ["温泉"], ["温泉"], ["おんせん"], "温泉付き is not treated as a headword"),
    ("asdc:034:7", "承知しました。|和室1室", ["和室"], ["和室"], ["わしつ"], ""),
    ("asdc:132:16", "いいですね!|ぜひ、お願い", ["ぜひ"], ["是非", "ぜひ"], ["ぜひ"], "hiragana word after punctuation"),
    ("asdc:097:12", "2人とも|小学生となります", ["小学生", "小学"], ["小学生", "小学"], ["しょうがくせい", "しょうがく"], ""),
    ("asdc:151:3", "ご|両親様との", ["両親", "ご両親"], ["両親", "ご両親", "御両親"], ["りょうしん", "ごりょうしん"], ""),
    ("asdc:174:2", "から|宿泊したいです", ["宿泊"], ["宿泊"], ["しゅくはく"], ""),
    ("asdc:148:6", "|富士吉田付近", ["富士吉田", "富士"], ["富士吉田", "富士"], ["ふじよしだ", "ふじ"], "place name; 富士 is the first element"),
    ("asdc:039:19", "「|離れ」のある", ["離れ"], ["離れ", "離れる"], ["はなれ", "はなれる"], "inside brackets"),
    ("asdc:014:10", "いいです。|できれば、清潔感", ["できれ", "できれば"], ["出来る", "できる", "できれば"], ["できる", "できれば"],
     "hiragana word after punctuation"),
    ("asdc:208:15", "|個別送迎ですね", ["個別", "個別送迎"], ["個別", "個別送迎"], ["こべつ", "こべつそうげい"], ""),
    ("asdc:178:3", "|海産物ですね", ["海産物", "海産"], ["海産物", "海産"], ["かいさんぶつ", "かいさん"], ""),
    ("asdc:038:6", "が|食べられるところ", ["食べられる", "食べられ", "食べ"], ["食べる", "食べられる"], ["たべる", "たべられる"], "potential form"),
    ("asdc:006:3", "ですが、|だいたいいつ頃", ["だいたい"], ["大体", "だいたい"], ["だいたい"], ""),
    ("asdc:199:12", "なので|デザートがついている", ["デザート"], ["デザート"], ["でざーと"], ""),
    ("asdc:157:13", "海産物の|コースがある", ["コース"], ["コース"], ["こーす"], ""),
]


def tap_and_spans(text, anchor, surfaces):
    before, _, after = anchor.partition("|")
    block = before + after
    if text.count(block) != 1:
        raise SystemExit(f"anchor is not unique or absent: {anchor!r} ({text.count(block)} matches)")
    tap_char = text.index(block) + len(before)
    spans = []
    for surface in surfaces:
        hits = [
            m.start() for m in re.finditer(re.escape(surface), text)
            if m.start() <= tap_char < m.start() + len(surface)
        ]
        if len(hits) != 1:
            raise SystemExit(f"span {surface!r} does not contain the tap exactly once in {text!r}")
        start = len(text[: hits[0]].encode())
        spans.append([start, start + len(surface.encode())])
    return len(text[:tap_char].encode()), spans


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--queue", type=Path, default=Path("docs/evaluation/horizon-3/review-v1/review-queue.jsonl"))
    parser.add_argument("--output", type=Path, default=Path("docs/evaluation/horizon-3/review-v1-model"))
    args = parser.parse_args()
    if args.output.exists():
        sys.exit("output directory exists; choose a new one")
    rows = [json.loads(line) for line in args.queue.read_text().splitlines() if line]
    by_id = {row["id"]: row for row in rows}
    if len(LABELS) != len(rows) or {label[0] for label in LABELS} != set(by_id):
        sys.exit("labels must cover each queue row exactly once")
    labelled = []
    for ident, anchor, surfaces, lemmas, readings, note in LABELS:
        row = dict(by_id[ident])
        for reading in readings:
            if not HIRAGANA.match(reading):
                sys.exit(f"{ident}: reading is not hiragana: {reading!r}")
        tap, spans = tap_and_spans(row["source_text"], anchor, surfaces)
        row.update(
            tap_utf8=tap, accepted_spans=spans, accepted_lemmas=lemmas, accepted_readings=readings,
            accepted_entries_by_dictionary=None, is_negative=False, annotation_status="pending",
            reviewer=REVIEWER, label_source="model", reviewer_note=note or None,
        )
        labelled.append(row)
    args.output.mkdir(parents=True)
    (args.output / "labels.jsonl").write_text(
        "".join(json.dumps(row, ensure_ascii=False) + "\n" for row in labelled))
    print(f"wrote {len(labelled)} labelled rows to {args.output / 'labels.jsonl'}")


if __name__ == "__main__":
    main()
