export class Visibility {
  visible = $state(true);

  readonly attach = (el: HTMLElement) => {
    const observer = new IntersectionObserver((entries) => {
      const entry = entries[entries.length - 1];
      if (!entry) return;
      const box = entry.boundingClientRect;
      this.visible = entry.isIntersecting && box.width > 0 && box.height > 0;
    });
    observer.observe(el);
    return () => observer.disconnect();
  };
}
