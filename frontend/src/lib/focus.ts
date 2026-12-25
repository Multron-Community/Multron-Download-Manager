export function defaultFocus(node: HTMLElement, enabled = true) {
  let frame = 0;
  const focus = () => {
    if (!enabled || !node.isConnected) return;
    if (node instanceof HTMLButtonElement && node.disabled) return;
    node.focus({ focusVisible: true } as FocusOptions);
  };
  const focusSoon = () => {
    focus();
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(focus);
  };
  if (enabled) focusSoon();
  return {
    update(next = true) {
      const was = enabled;
      enabled = next;
      if (next && !was) focusSoon();
    },
    destroy() {
      cancelAnimationFrame(frame);
    }
  };
}
