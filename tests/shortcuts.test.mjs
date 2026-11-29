import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../assets/shortcuts.js", import.meta.url), "utf8");

function loadShortcuts() {
    class HTMLElement {}
    const window = {};
    const document = {};
    runInNewContext(source, { window, document, HTMLElement });
    return { window, document, HTMLElement };
}

test("queue shortcuts take precedence when eligible and otherwise fall back to navigation", () => {
    const { window } = loadShortcuts();
    const state = { counterImageIndex: 2, counterImageTotal: 3 };
    const withSelection = { ...state, queueSelected: true };
    const resolveAction = window.piclrResolveAppAction;

    assert.equal(resolveAction({ code: "ArrowUp", shiftKey: true }, state), "queue-prev");
    assert.equal(resolveAction({ code: "KeyJ", key: "J", shiftKey: true }, state), "queue-next");
    assert.equal(resolveAction({ key: "H", shiftKey: true }, withSelection), "queue-remove-selected");
    assert.equal(resolveAction({ key: "L", shiftKey: true }, withSelection), "queue-apply-selected");
    assert.equal(resolveAction({ key: "L", shiftKey: true }, state), "right");
    assert.equal(resolveAction({ key: "k" }, state), "prev");
    assert.equal(resolveAction({ code: "BracketRight", key: "}" }, state), "jump-next");
    assert.equal(resolveAction({}, state), "");
});

test("directory shortcuts respect the parent link, current path, and navigation bounds", () => {
    const { window } = loadShortcuts();
    const state = {
        sidebarExpanded: true,
        sidebarSelectedKind: "directory",
        sidebarSelectedIndex: 0,
        sidebarListLen: 2,
        currentPath: "/",
    };
    const parent = { ...state, sidebarSelectedParent: true };
    const resolveAction = window.piclrResolveAppAction;

    assert.equal(resolveAction({ key: "ArrowLeft" }, state), "");
    assert.equal(resolveAction({ key: "ArrowUp" }, state), "");
    assert.equal(resolveAction({ key: "ArrowDown" }, state), "next");
    assert.equal(resolveAction({ key: "Enter" }, parent), "open-directory");
    assert.equal(resolveAction({ key: "Enter", ctrlKey: true }, state), "rename-directory");
    assert.equal(resolveAction({ key: "Enter", ctrlKey: true }, parent), "");
    assert.equal(resolveAction({ key: "Delete", ctrlKey: true }, state), "delete-directory");
    assert.equal(resolveAction({ key: "Delete", ctrlKey: true }, parent), "");
    assert.equal(resolveAction({ key: "o", ctrlKey: true }, state), "open-location");
});

test("modal keys wrap focus and activate the focused button", () => {
    const { window, document, HTMLElement } = loadShortcuts();
    const calls = [];
    const buttons = [0, 1].map((index) => ({
        focus: ({ preventScroll }) => calls.push(["focus", index, preventScroll]),
        click: () => calls.push(["click", index]),
    }));
    const modal = new HTMLElement();
    modal.tagName = "MODAL-HELP";
    modal.querySelectorAll = () => buttons;
    document.getElementById = () => modal;
    document.activeElement = buttons[0];

    assert.equal(window.piclrHandleModalKeydown({ key: "ArrowLeft" }), true);
    document.activeElement = buttons[1];
    assert.equal(window.piclrHandleModalKeydown({ key: "Enter" }), true);
    assert.equal(window.piclrHandleModalKeydown({ key: "Escape" }), false);
    assert.deepEqual(calls, [["focus", 1, true], ["click", 1]]);
});
