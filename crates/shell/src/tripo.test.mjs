// Offline fixtures for the actual Ego script. No browser, account or package install required.
import { strict as assert } from "node:assert";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const script = readFileSync(new URL("./tripo.js", import.meta.url), "utf8");
const china = "https://studio.tripo3d.com";

async function counter({ origin = china, signedIn = true, icon = true, header = "80", details = "80", label = "我的积分", batches = [] } = {}) {
    const visible = { getClientRects: () => [{}], getBoundingClientRect: () => ({ top: 24 }) };
    const menu = { querySelector: () => signedIn ? visible : null };
    const value = { ...visible, innerText: header, parentElement: { parentElement: menu } };
    const row = { ...visible, innerText: details, parentElement: { previousElementSibling: { innerText: label } } };
    row.parentElement.nextElementSibling = { children: batches.map(([amount, date]) => ({
        ...visible, children: [{ innerText: amount }, { innerText: date }],
    })) };
    let opened = false;
    const document = {
        querySelectorAll(selector) {
            if (selector.includes("referral")) return [value]; // Decoy campaign counter.
            if (selector.includes("bolt:search")) return icon ? [value] : [];
            if (selector.includes("dialog") && opened && details !== null) return [row];
            return [];
        },
    };
    const page = {
        goto: async url => assert.equal(url, china + "/"),
        click: async () => { opened = true; },
        waitForFunction: async (fn, arg) => Boolean(fn(arg)),
        evaluate: async (fn, arg) => fn(arg),
    };
    const output = [];
    await runInNewContext("(async () => {" + script + "})()", {
        document, location: { origin }, console: { log: text => output.push(text) },
        space: "fixture", createTaskSpace: async () => ({ page: () => page }),
    });
    return { opened, output };
}

test("no interaction with other origins, a logged-out page or the referral counter", async () => {
    for (const input of [{ origin: "https://studio.tripo3d.ai" }, { signedIn: false }, { icon: false }]) {
        assert.deepEqual(await counter(input), { opened: false, output: [] });
    }
});
test("a loading zero, a disagreement or an unrelated number cannot replace the cache", async () => {
    for (const input of [{ header: "0", details: null }, { header: "0" }, { label: "使用记录" }, { header: "99+", details: "99+" }]) {
        assert.deepEqual((await counter(input)).output, []);
    }
});
test("the renewal of a plan cannot stand in for a credit expiry", async () => {
    for (const batches of [[["80", "套餐到期 2031-11-19 23:59:59"]], [["81", "到期 2031-11-19 23:59:59"]], [["0", "到期 2031-11-19 23:59:59"]]]) {
        assert.deepEqual((await counter({ batches })).output, ["SMOOTH_STUDIO=80"]);
    }
});
test("only the earliest verified credit batch is reported", async () => {
    const batches = [["50", "到期 2031-11-19 23:59:59"], ["20", "到期 2031-01-19 23:59:59"], ["10", "到期 2031-01-19 23:59:59"]];
    assert.deepEqual((await counter({ batches })).output, ["SMOOTH_STUDIO=80", "SMOOTH_EXPIRY=30@2031-01-19 23:59:59"]);
});
test("a confirmed zero is valid and grouping separators are normalized", async () => {
    assert.deepEqual((await counter({ header: "0", details: "0" })).output, ["SMOOTH_STUDIO=0"]);
    assert.deepEqual((await counter({ header: "1,234", details: "1234" })).output, ["SMOOTH_STUDIO=1234"]);
});
