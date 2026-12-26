import assert from "node:assert/strict";
import { test } from "node:test";
import * as m from "../src/prepare/model.js";

/** @param {number} page @param {string} [num] @param {string} [title] */
const mark = (page, num = "", title = "") => ({ page, num, title });
const volume = (/** @type {[string, number][]} */ ...ch) => {
  let start = 0;
  const chapters = ch.map(([key, pages]) => ({ key, known: true, start: (start += pages) - pages, pages }));
  return { name: "Rain v01", path: "", number: 1, method: "marked", chapters, pages: Array.from({ length: start }, (_, i) => `${i}.png`) };
};

test("chapter numbers are written one way", () => {
  assert.deepEqual(["012", "12x5", "12.0", " 7 ", "x", ""].map(m.key), ["12", "12.5", "12", "7", null, null]);
});

test("marks count on, and pages before the first are an extra", () => {
  assert.deepEqual(m.rows([mark(30), mark(4, "13"), mark(50, "14.5"), mark(60)]).map((r) => [r.page, r.key]), [[0, "12.5"], [4, "13"], [30, "14"], [50, "14.5"], [60, "15"]]);
  assert.deepEqual(m.toBreaks([mark(4, "13"), mark(30)]), { starts: [4, 30], first: 13, nums: ["13", "14"] });
  assert.equal(m.rows([])[0].key, "1");
});

test("toggling, spreading and renumbering", () => {
  assert.deepEqual(m.toggle(m.toggle([mark(0, "1")], 9), 0).map((x) => x.page), [9]);
  assert.deepEqual(m.every(20, 50).map((x) => x.page), [0, 20, 40]);
  assert.deepEqual(m.numberFrom([mark(0, "1"), mark(5, "1.5"), mark(9)], 8).map((x) => x.num), ["8", "8.5", "9"]);
  assert.deepEqual(m.add([mark(5, "2", "T")], [5, 9]).map((x) => x.title), ["T", ""]);
});

test("one number changed keeps every start", () => {
  const v = volume(["1", 10], ["2", 12]);
  assert.deepEqual(m.renumber(v, 1, "07"), { starts: [0, 10], first: 1, nums: ["1", "7"] });
  assert.equal(m.renumber(v, 1, "2"), null);
  assert.equal(m.renumber(v, 1, "two"), null);
});

test("a contents page gives marks, moved by the offset", () => {
  const e = (/** @type {number|null} */ num, /** @type {number} */ printed) => ({ num, title: ` T${num} `, printed, index: null, snapped: false });
  const got = m.fromContents(m.shifted([e(5, 3), e(null, 20), e(6, 99)], 2, 40));
  assert.deepEqual(got, [mark(4, "5", "T5"), mark(21, "5.5", "Tnull")]);
});

test("names and doubles are what the server says", () => {
  assert.equal(m.fileName("12.5", 3, "What: is?"), "Chapter 012.5 (V03) - What_ is_.cbz");
  const two = [volume(["1", 3]), { ...volume(["1", 3]), name: "Rain v01b" }];
  assert.deepEqual([...m.twice(two, {})], ["1|1"]);
  assert.equal(m.twice(two, { "Rain v01b": ["1"] }).size, 0);
  assert.equal(m.ranges([0, 1, 2, 8]), "1–3, 9");
});
