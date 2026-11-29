(() => {
    const modalArrowSteps = new Map([
        ["ArrowLeft", -1],
        ["ArrowUp", -1],
        ["ArrowRight", 1],
        ["ArrowDown", 1],
    ]);

    function moveModalFocus(buttons, index, step) {
        const nextIndex = index < 0
            ? (step > 0 ? 0 : buttons.length - 1)
            : (index + step + buttons.length) % buttons.length;
        buttons[nextIndex].focus({ preventScroll: true });
    }

    window.piclrHandleModalKeydown = (evt) => {
        const modal = document.getElementById("modal");
        if (!(modal instanceof HTMLElement) || modal.tagName === "MODAL-NONE") {
            return false;
        }
        const buttons = Array.from(modal.querySelectorAll("button:not([disabled])"));
        if (buttons.length === 0) return false;

        const index = buttons.indexOf(document.activeElement);
        const step = modalArrowSteps.get(evt.key);
        if (step) {
            moveModalFocus(buttons, index, step);
            return true;
        }
        if (evt.key !== "Enter") return false;

        if (index >= 0) {
            buttons[index].click();
        } else {
            buttons[0].focus({ preventScroll: true });
        }
        return true;
    };

    function directorySelected(state) {
        return state.sidebarExpanded && state.sidebarSelectedKind === "directory";
    }

    function canMoveLeft(_evt, state) {
        return !(directorySelected(state) && state.currentPath === "/");
    }

    function canMoveUp(_evt, state) {
        return state.sidebarExpanded ? state.sidebarSelectedIndex > 0 : state.counterImageIndex > 1;
    }

    function canMoveDown(_evt, state) {
        return state.sidebarExpanded
            ? state.sidebarSelectedIndex < state.sidebarListLen - 1
            : state.counterImageIndex < state.counterImageTotal;
    }

    function canOpenDirectory(evt, state) {
        return !evt.ctrlKey && directorySelected(state);
    }

    function canModifyDirectory(evt, state) {
        return evt.ctrlKey && directorySelected(state) && !state.sidebarSelectedParent;
    }

    const shifted = (evt) => evt.shiftKey;
    const controlPressed = (evt) => evt.ctrlKey;
    const shiftedQueueSelection = (evt, state) => evt.shiftKey && state.queueSelected;

    // Try the bindings in order so shifted queue commands take precedence over navigation.
    const shortcuts = [
        { code: "ArrowUp", keys: ["K"], action: "queue-prev", when: shifted },
        { code: "ArrowDown", keys: ["J"], action: "queue-next", when: shifted },
        { code: "ArrowLeft", keys: ["H"], action: "queue-remove-selected", when: shiftedQueueSelection },
        { code: "ArrowRight", keys: ["L"], action: "queue-apply-selected", when: shiftedQueueSelection },
        { code: "BracketRight", keys: ["]"], action: "jump-next" },
        { code: "BracketLeft", keys: ["["], action: "jump-prev" },
        { code: "ArrowLeft", keys: ["h", "H"], action: "left", when: canMoveLeft },
        { code: "ArrowRight", keys: ["l", "L"], action: "right" },
        { code: "ArrowUp", keys: ["k", "K"], action: "prev", when: canMoveUp },
        { code: "ArrowDown", keys: ["j", "J"], action: "next", when: canMoveDown },
        { code: "Home", action: "home" },
        { code: "End", action: "end" },
        { keys: ["o", "O"], action: "open-location", when: controlPressed },
        { keys: ["f", "F"], action: "toggle-files" },
        { keys: ["Enter"], action: "rename-directory", when: canModifyDirectory },
        { keys: ["Enter"], action: "open-directory", when: canOpenDirectory },
        { keys: ["Delete"], action: "delete-directory", when: canModifyDirectory },
        { keys: ["A"], action: "apply-request", when: shifted },
        { keys: ["u", "U"], action: "undo" },
        { keys: ["q", "Q"], action: "queue-toggle" },
        { keys: ["?"], action: "help" },
        { code: "Escape", action: "close" },
    ];

    function matchesKey(shortcut, code, key) {
        return (shortcut.code !== undefined && shortcut.code === code) || shortcut.keys?.includes(key);
    }

    window.piclrResolveAppAction = (evt, state) => {
        const code = evt.code || evt.key;
        const shortcut = shortcuts.find((binding) =>
            matchesKey(binding, code, evt.key) && (!binding.when || binding.when(evt, state)),
        );
        return shortcut?.action ?? "";
    };
})();
