import type { ReactNode } from "react";

/**
 * Small, safe Markdown renderer for streamed AI answers. It never injects raw
 * HTML: headings, lists, blockquotes, fenced code, paragraphs, bold, italic,
 * and inline code are rendered as React elements.
 */
function renderInline(text: string, keyPrefix: string): ReactNode[] {
  const nodes: ReactNode[] = [];
  let index = 0;
  let plainStart = 0;
  const pushPlain = (end: number) => {
    if (end > plainStart) {
      const value = text.slice(plainStart, end);
      nodes.push(<span key={`${keyPrefix}-p-${plainStart}`}>{value}</span>);
    }
  };
  while (index < text.length) {
    if (text.startsWith("**", index)) {
      const end = text.indexOf("**", index + 2);
      if (end > index + 2) {
        pushPlain(index);
        nodes.push(
          <strong key={`${keyPrefix}-b-${index}`}>
            {renderInline(text.slice(index + 2, end), `${keyPrefix}-b-${index}`)}
          </strong>,
        );
        index = end + 2;
        plainStart = index;
        continue;
      }
    }
    if (text[index] === "`") {
      const end = text.indexOf("`", index + 1);
      if (end > index + 1) {
        pushPlain(index);
        nodes.push(
          <code key={`${keyPrefix}-c-${index}`}>
            {text.slice(index + 1, end)}
          </code>,
        );
        index = end + 1;
        plainStart = index;
        continue;
      }
    }
    if (
      text[index] === "*" &&
      text[index + 1] !== "*" &&
      text[index - 1] !== "*"
    ) {
      const end = text.indexOf("*", index + 1);
      if (end > index + 1) {
        pushPlain(index);
        nodes.push(
          <em key={`${keyPrefix}-i-${index}`}>
            {renderInline(text.slice(index + 1, end), `${keyPrefix}-i-${index}`)}
          </em>,
        );
        index = end + 1;
        plainStart = index;
        continue;
      }
    }
    index += 1;
  }
  pushPlain(text.length);
  if (nodes.length === 0) {
    return [<span key={`${keyPrefix}-empty`}>{text}</span>];
  }
  return nodes;
}

export function AiMarkdown({ content }: { content: string }) {
  const lines = content.replace(/\r\n/g, "\n").split("\n");
  const blocks: ReactNode[] = [];
  let index = 0;
  let blockKey = 0;

  while (index < lines.length) {
    const line = lines[index];
    if (line.trim() === "") {
      index += 1;
      continue;
    }
    if (line.trimStart().startsWith("```")) {
      const codeLines: string[] = [];
      index += 1;
      while (index < lines.length && !lines[index].trimStart().startsWith("```")) {
        codeLines.push(lines[index]);
        index += 1;
      }
      if (index < lines.length) index += 1;
      blocks.push(
        <pre key={`block-${blockKey++}`} className="ai-md-code">
          <code>{codeLines.join("\n")}</code>
        </pre>,
      );
      continue;
    }
    const heading = /^(#{1,4})\s+(.*)$/.exec(line);
    if (heading) {
      const level = heading[1].length;
      const content = renderInline(heading[2], `h-${blockKey}`);
      if (level === 1) blocks.push(<h3 key={`block-${blockKey++}`}>{content}</h3>);
      else if (level === 2) blocks.push(<h4 key={`block-${blockKey++}`}>{content}</h4>);
      else blocks.push(<h5 key={`block-${blockKey++}`}>{content}</h5>);
      index += 1;
      continue;
    }
    if (/^\s*[-*]\s+/.test(line)) {
      const items: string[] = [];
      while (index < lines.length && /^\s*[-*]\s+/.test(lines[index])) {
        items.push(lines[index].replace(/^\s*[-*]\s+/, ""));
        index += 1;
      }
      blocks.push(
        <ul key={`block-${blockKey++}`}>
          {items.map((item, itemIndex) => (
            <li key={`item-${itemIndex}`}>
              {renderInline(item, `ul-${blockKey}-${itemIndex}`)}
            </li>
          ))}
        </ul>,
      );
      continue;
    }
    if (/^\s*\d+\.\s+/.test(line)) {
      const items: string[] = [];
      while (index < lines.length && /^\s*\d+\.\s+/.test(lines[index])) {
        items.push(lines[index].replace(/^\s*\d+\.\s+/, ""));
        index += 1;
      }
      blocks.push(
        <ol key={`block-${blockKey++}`}>
          {items.map((item, itemIndex) => (
            <li key={`item-${itemIndex}`}>
              {renderInline(item, `ol-${blockKey}-${itemIndex}`)}
            </li>
          ))}
        </ol>,
      );
      continue;
    }
    if (line.trimStart().startsWith("> ")) {
      const quoteLines: string[] = [];
      while (index < lines.length && lines[index].trimStart().startsWith("> ")) {
        quoteLines.push(lines[index].replace(/^\s*>\s?/, ""));
        index += 1;
      }
      blocks.push(
        <blockquote key={`block-${blockKey++}`}>
          {renderInline(quoteLines.join("\n"), `quote-${blockKey}`)}
        </blockquote>,
      );
      continue;
    }
    const paragraphLines: string[] = [line];
    index += 1;
    while (
      index < lines.length &&
      lines[index].trim() !== "" &&
      !/^(#{1,4})\s+/.test(lines[index]) &&
      !/^\s*[-*]\s+/.test(lines[index]) &&
      !/^\s*\d+\.\s+/.test(lines[index]) &&
      !lines[index].trimStart().startsWith("```") &&
      !lines[index].trimStart().startsWith("> ")
    ) {
      paragraphLines.push(lines[index]);
      index += 1;
    }
    blocks.push(
      <p key={`block-${blockKey++}`}>
        {renderInline(paragraphLines.join("\n"), `p-${blockKey}`)}
      </p>,
    );
  }

  if (blocks.length === 0) {
    return null;
  }
  return <div className="ai-markdown">{blocks}</div>;
}
