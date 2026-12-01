/**
 * Extract local Markdown/HTML link targets for documentation checks.
 * Read-only helper — no filesystem access.
 */

/** Remove fenced code blocks (``` / ~~~) so sample links are not checked. */
export function stripFencedCodeBlocks(markdown) {
  const lines = String(markdown).split("\n");
  const out = [];
  let fence = null;
  for (const line of lines) {
    const open = line.match(/^(`{3,}|~{3,})/);
    if (fence) {
      if (open && open[1][0] === fence[0] && open[1].length >= fence.length) fence = null;
      continue;
    }
    if (open) {
      fence = open[1];
      continue;
    }
    out.push(line);
  }
  return out.join("\n");
}

function decodeHref(raw) {
  const trimmed = String(raw).trim();
  try {
    return decodeURIComponent(trimmed);
  } catch {
    return trimmed;
  }
}

/** Parse destination inside (...) allowing nested parentheses and optional title. */
export function parseLinkDestination(insideParens) {
  const s = String(insideParens).trim();
  if (!s) return "";
  if (s[0] === "<") {
    const end = s.indexOf(">");
    if (end === -1) return "";
    return decodeHref(s.slice(1, end).trim());
  }
  let i = 0;
  let depth = 0;
  while (i < s.length) {
    const ch = s[i];
    if (ch === "\\" && i + 1 < s.length) {
      i += 2;
      continue;
    }
    if (ch === "(") depth += 1;
    else if (ch === ")") {
      if (depth === 0) break;
      depth -= 1;
    } else if ((ch === " " || ch === "\t" || ch === "\n") && depth === 0) {
      break;
    }
    i += 1;
  }
  return decodeHref(s.slice(0, i).trim());
}

/**
 * Collect local href/src targets from Markdown source.
 * Skips http(s)/mailto.
 */
export function extractLocalLinkTargets(markdown) {
  const text = stripFencedCodeBlocks(markdown);
  const out = [];
  const push = (href) => {
    if (!href) return;
    if (/^(https?:|mailto:)/i.test(href)) return;
    out.push(href);
  };

  const inlineRe = /!?\[([^\]]*)]\(/g;
  let m;
  while ((m = inlineRe.exec(text)) !== null) {
    const start = m.index + m[0].length;
    let depth = 1;
    let i = start;
    while (i < text.length && depth > 0) {
      const ch = text[i];
      if (ch === "\\" && i + 1 < text.length) {
        i += 2;
        continue;
      }
      if (ch === "(") depth += 1;
      else if (ch === ")") depth -= 1;
      if (depth === 0) break;
      i += 1;
    }
    if (depth !== 0) continue;
    push(parseLinkDestination(text.slice(start, i)));
  }

  const defRe = /^\s{0,3}\[[^\]]+]:\s*(\S+)/gm;
  while ((m = defRe.exec(text)) !== null) {
    let dest = m[1];
    if (dest.startsWith("<") && dest.endsWith(">")) dest = dest.slice(1, -1);
    push(decodeHref(dest));
  }

  const htmlRe = /\b(?:src|href)=["']([^"']+)["']/gi;
  while ((m = htmlRe.exec(text)) !== null) {
    push(decodeHref(m[1]));
  }

  return out;
}

/** Path part for existence check: drop #fragment and optional :lineno suffix. */
export function linkLocator(href) {
  const noHash = String(href).split("#")[0];
  return noHash.replace(/:\d+$/, "").trim();
}
