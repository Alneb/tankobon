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
  assert.deepEqual(m.toBreaks([mark(4, "13"), mark(30)]), { starts: [4, 30], first: 13, nums: ["13", ""] });
  assert.equal(m.rows([])[0].key, "1");
});

test("toggling, spreading and renumbering", () => {
  assert.deepEqual(m.toggle(m.toggle([mark(0, "1")], 9), 0).map((x) => x.page), [9]);
  assert.deepEqual(m.every(20, 50).map((x) => x.page), [0, 20, 40]);
  assert.deepEqual(m.numberFrom([mark(0, "1"), mark(5, "1.5"), mark(9)], 8).map((x) => x.num), ["8", "8.5", "9"]);
  assert.deepEqual(m.add([mark(5, "2", "T")], [5, 9]).map((x) => x.title), ["T", ""]);
});

test("one number changed: counted ones follow, known ones stay", () => {
  const v = volume(["1", 10], ["2", 12], ["3", 9]);
  assert.deepEqual(m.toBreaks(m.renumber(v, undefined, 1, "07")).nums, ["1", "7", "3"]);
  const counted = { ...v, chapters: v.chapters.map((c) => ({ ...c, known: false })) };
  assert.deepEqual(m.rows(m.renumber(counted, undefined, 0, "13")).map((r) => r.key), ["13", "14", "15"]);
  assert.equal(m.renumber(v, undefined, 1, "2"), null);
  assert.equal(m.renumber(v, undefined, 1, "two"), null);
  // What is saved opens the same.
  const b = m.toBreaks([mark(4, "13"), mark(30), mark(40, "20")]);
  assert.deepEqual(m.rows(m.marksOf(v, b, { 14: "T" })).map((r) => [r.key, r.title]), [["12.5", "Extras"], ["13", ""], ["14", "T"], ["20", ""]]);
});

test("in a volume without clues, the first start marked is the first chapter", () => {
  const v = { ...volume(["1", 90]), method: "whole" };
  v.chapters[0].known = false;
  const marks = m.toggle(m.marksOf(v, undefined, {}), 5);
  assert.deepEqual(m.rows(marks).map((r) => [r.page, r.key]), [[0, "0.5"], [5, "1"]]);
  v.chapters[0].known = true;
  assert.equal(m.marksOf(v, undefined, {}).length, 1);
});

test("titles go with their pages", () => {
  const before = m.rows([mark(0, "1"), mark(10, "2")]);
  const after = m.rows([mark(0, "2"), mark(10, "3")]);
  assert.deepEqual(m.retitled({ 1: "A", 2: "B" }, before, after, new Set()), { 2: "A", 3: "B" });
  assert.deepEqual(m.titledBy({ 1: "A", 2: "B", 9: "Z" }, ["1", "2"], [mark(4, "1", "New"), mark(9)], new Set()), { 0.5: "Extras", 1: "New", 9: "Z" });
  assert.deepEqual(m.leftOut(["2"], before, after), ["3"]);
  assert.deepEqual(m.firstOf([{ titles: { 1: "a" } }, { titles: { 1: "b", 2: "c" } }]), { 1: "a", 2: "c" });
  assert.deepEqual(m.retitled({ 1: "A" }, before, m.rows([mark(0, "5"), mark(10)]), new Set(["1"])), { 1: "A", 5: "A" });
});

test("moving, extras, between, splitting, copying", () => {
  const ms = [mark(0, "1"), mark(10), mark(20)];
  assert.deepEqual(m.move(ms, 10, 12, 30).map((x) => x.page), [0, 12, 20]);
  assert.equal(m.move(ms, 10, 20, 30), ms);
  assert.equal(m.move(ms, 10, 99, 30), ms);
  const extra = m.toggleExtra(ms, 10);
  assert.deepEqual(m.rows(extra).map((r) => r.key), ["1", "1.5", "2"]);
  assert.deepEqual(m.rows(m.toggleExtra(extra, 10)).map((r) => r.key), ["1", "2", "3"]);
  assert.equal(m.between(ms, 20, 30), 25);
  assert.equal(m.between([mark(0), mark(1)], 0, 9), null);
  assert.deepEqual(m.split(3, 31).map((x) => x.page), [0, 10, 21]);
  assert.deepEqual(m.rows(m.copied([mark(0, "7")], { starts: [0, 9, 50] }, 40)).map((r) => [r.page, r.key]), [[0, "7"], [9, "8"]]);
});

test("find and replace, and a range of rows", () => {
  assert.deepEqual(m.replaced({ 1: "A [x]", 2: "B" }, ["1", "2"], "\\s*\\[.*?\\]$", "", true), { 1: "A" });
  assert.deepEqual(m.replaced({ 1: "A.B" }, ["1"], ".", " ", false), { 1: "A B" });
  assert.throws(() => m.replaced({ 1: "A" }, ["1"], "(", "", true));
  assert.deepEqual(m.range(["9"], ["1", "2", "3", "4"], 2, 1, false), ["9", "2", "3"]);
  assert.deepEqual(m.range(["2", "3"], ["1", "2", "3"], 0, 2, true), []);
});

test("the offset follows the marks", () => {
  const e = [1, 10, 19].map((printed, i) => ({ num: i + 1, title: "", printed, index: null, snapped: false }));
  assert.deepEqual(m.fit(e, [mark(3), mark(12)], 0), { offset: 3, hits: 2 });
  assert.equal(m.fit(e, [mark(3)], 0), null);
});

test("a contents page merges with what is marked", () => {
  const e = (/** @type {number} */ num, /** @type {number} */ index, title = "") => ({ num, title, printed: null, index, snapped: false });
  const got = m.merged([mark(0, "1", "Mine"), mark(10), mark(20, "2.5", "Extra")], [e(1, 3), e(2, 11, "Two"), e(3, 30)]);
  assert.deepEqual(m.rows(got).filter((r) => !r.front).map((r) => [r.page, r.key, r.title]), [[3, "1", "Mine"], [11, "2", "Two"], [20, "2.5", "Extra"], [30, "3", ""]]);
  assert.deepEqual(m.merged([mark(0, "1")], [e(5, 3)]).map((x) => x.num), ["5"]);
  assert.deepEqual(m.rescued("~ 12) The Rain ..... 45"), { num: 12, title: "The Rain", printed: 45, index: null, snapped: false });
  assert.equal(m.rescued("Epilogue").num, null);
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
