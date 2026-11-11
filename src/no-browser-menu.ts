/**
 * Turns off the browser's right-click menu (Aggiorna, Salva con nome, Stampa...): Buddy is an app,
 * not a web page. Text fields keep it, so copy and paste still work there.
 * `onMenu`, if given, runs instead (the mascot shows Buddy's own menu).
 */
export function blockBrowserMenu(onMenu?: (event: MouseEvent) => void): void {
  document.addEventListener("contextmenu", (event) => {
    const target = event.target as HTMLElement | null;
    if (target?.closest("input, textarea, [contenteditable='true']")) return;
    event.preventDefault();
    onMenu?.(event);
  });
}
