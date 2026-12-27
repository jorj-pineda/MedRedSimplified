import { useState } from "react";
import { licenses } from "../backend";

export function Licenses({ title }: { title: string }) {
  const [text, setText] = useState("");

  return (
    <details
      className="licenses"
      onToggle={() => {
        if (!text) void licenses().then(setText);
      }}
    >
      <summary>{title}</summary>
      {/* It can scroll on its own, so the arrow keys must reach it. The licenses are in English. */}
      <pre tabIndex={0} lang="en" role="region" aria-label={title}>
        {text}
      </pre>
    </details>
  );
}
