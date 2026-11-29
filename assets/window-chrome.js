(() => {
    const tauriWindowChromeEnabled = document.documentElement.dataset.tauriWindowChrome === "true";

    function getTauriInvoke() {
        return window.__TAURI__?.core?.invoke ||
            window.__TAURI__?.invoke ||
            window.__TAURI_INTERNALS__?.invoke;
    }

    window.piclrInvokeTauriCommand = async (command, payload = {}) => {
        if (!tauriWindowChromeEnabled) return null;
        const invoke = getTauriInvoke();
        return typeof invoke === "function" ? invoke(command, payload) : null;
    };

    async function runWindowCommand(command, failureMessage) {
        try {
            await window.piclrInvokeTauriCommand?.(command);
        } catch (err) {
            console.warn(failureMessage, err);
        }
    }

    window.piclrWindowMinimize = () => runWindowCommand("window_minimize", "window minimize failed");
    window.piclrWindowToggleMaximize = () => runWindowCommand("window_toggle_maximize", "window maximize toggle failed");
    window.piclrWindowClose = () => runWindowCommand("window_close", "window close failed");
    window.piclrStartWindowDrag = () => runWindowCommand("window_start_dragging", "window drag failed");

    window.piclrWindowMenuOpen = false;
    window.piclrSetWindowMenuOpen = (open) => {
        const menu = document.getElementById("window-menu");
        if (!(menu instanceof HTMLElement)) return;
        window.piclrWindowMenuOpen = !!open;
        menu.classList.toggle("open", !!open);
    };
    window.piclrToggleWindowMenu = () => {
        window.piclrSetWindowMenuOpen?.(!window.piclrWindowMenuOpen);
    };
    window.piclrCloseWindowMenu = () => {
        window.piclrSetWindowMenuOpen?.(false);
    };
    window.piclrHandleWindowMenuAction = async (action) => {
        window.piclrCloseWindowMenu?.();
        if (action === "about") {
            await fetch("/cmd/help", { method: "POST" });
            return;
        }
        if (action === "open-location") {
            await window.piclrSelectRootDirectory?.();
            return;
        }
        if (action === "exit") {
            await window.piclrWindowClose?.();
        }
    };

    document.addEventListener("mousedown", (evt) => {
        const menu = document.getElementById("window-menu");
        if (!(menu instanceof HTMLElement)) return;
        if (menu.contains(evt.target)) return;
        window.piclrCloseWindowMenu?.();
    });

    window.piclrSelectRootDirectory = async () => {
        if (!tauriWindowChromeEnabled) {
            return;
        }
        let selected = null;
        try {
            selected = await window.piclrInvokeTauriCommand?.("pick_directory");
        } catch {
            return;
        }
        if (typeof selected !== "string" || selected.trim().length === 0) {
            return;
        }
        await fetch("/cmd/files/root/select", {
            method: "POST",
            headers: { "content-type": "application/json" },
            body: JSON.stringify({ path: selected }),
        });
    };
})();
