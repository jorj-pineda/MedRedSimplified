import { useEffect, useRef } from "react";

// It covers the bottom of the window, and it is taller with large text or in a narrow window. The
// browser must know its height. Without it, Space and Page Down skip the lines behind it, and a
// button that gets the focus can stay there.
export function Disclaimer({ text }: { text: string }) {
  const footer = useRef<HTMLElement>(null);

  useEffect(() => {
    const element = footer.current;
    if (!element) return;
    const observer = new ResizeObserver(() => {
      const height = Math.ceil(element.getBoundingClientRect().height);
      document.documentElement.style.scrollPaddingBottom = `${height}px`;
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  return <footer ref={footer}>{text}</footer>;
}
