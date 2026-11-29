(() => {
    window.piclrInitModal = (modal) => {
        if (!(modal instanceof HTMLElement)) return;
        const closeButton = modal.querySelector(
            "button[data-on\\:click*=\"/cmd/close\"]",
        );
        if (!(closeButton instanceof HTMLButtonElement)) return;
        requestAnimationFrame(() => closeButton.focus({ preventScroll: true }));
    };

    window.piclrInitQueueSidebarList = (list) => {
        if (!(list instanceof HTMLElement)) return;
        const current = list.querySelector(".log-entry-current");
        if (!(current instanceof HTMLElement)) return;
        requestAnimationFrame(() => {
            const listRect = list.getBoundingClientRect();
            const itemRect = current.getBoundingClientRect();
            const outsideView =
                itemRect.top < listRect.top || itemRect.bottom > listRect.bottom;
            if (outsideView) {
                current.scrollIntoView({ block: "nearest", inline: "nearest" });
            }
        });
    };

    window.piclrInitSidebarList = (list) => {
        if (!(list instanceof HTMLElement)) return;
        const current = list.querySelector(".log-entry-current");
        if (!(current instanceof HTMLElement)) return;
        requestAnimationFrame(() =>
            current.scrollIntoView({ block: "nearest", inline: "nearest" }),
        );
    };

    window.piclrPromptRenameDirectory = () => {
        const nextName = window.prompt("Rename directory to:", "");
        if (!nextName) {
            return;
        }
        const signalInput = document.getElementById("directory-rename-signal");
        if (!(signalInput instanceof HTMLInputElement)) return;
        signalInput.value = nextName;
        signalInput.dispatchEvent(new Event("input", { bubbles: true }));
        signalInput.dispatchEvent(new Event("change", { bubbles: true }));
    };
})();
