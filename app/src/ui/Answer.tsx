import { useRef, type ComponentProps } from "react";
import Markdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { Copy } from "./icons";
import { showToast } from "./kit/toasts";

function copy(text: string, said: string) {
  void navigator.clipboard.writeText(text);
  showToast({ kind: "done", text: said });
}

/** Where an address really leads, as the browser would read it. */
const siteOf = (href: string) => (URL.canParse(href) && new URL(href).host) || href;

function Code({ children }: ComponentProps<"pre">) {
  const box = useRef<HTMLPreElement>(null);
  return (
    <div className="answer-code">
      <pre ref={box} tabIndex={0}>
        {children}
      </pre>
      <button
        type="button"
        className="btn btn-small btn-quiet"
        aria-label="Copy the code"
        title="Copy"
        onClick={() => copy(box.current?.textContent ?? "", "Code copied.")}
      >
        <Copy size={14} aria-hidden="true" />
      </button>
    </div>
  );
}

/* Text a model wrote. Nothing in it may load or run: HTML is dropped, pictures
   are not fetched, and a link is its words with the site beside them. It cannot
   be followed: a press copies the whole address. */
const SAFE: Components = {
  a: ({ href, children }) => {
    if (!href) return <span>{children}</span>;
    const words = [children].flat().join("");
    return (
      <button
        type="button"
        className="answer-link"
        title={`Copy ${href}`}
        onClick={() => copy(href, "Address copied.")}
      >
        {children}
        {![href, siteOf(href)].includes(words) && <span className="answer-site"> {siteOf(href)}</span>}
      </button>
    );
  },
  img: ({ src, alt }) => (
    <span>
      [picture: {alt || "no description"}]{typeof src === "string" && src ? ` (${src})` : ""}
    </span>
  ),
  pre: Code,
  table: ({ children }) => (
    <div className="answer-table" role="region" aria-label="Table" tabIndex={0}>
      <table>{children}</table>
    </div>
  ),
};

export function Answer({ text }: { text: string }) {
  return (
    <div className="answer selectable">
      <Markdown remarkPlugins={[remarkGfm]} skipHtml components={SAFE}>
        {text}
      </Markdown>
    </div>
  );
}
