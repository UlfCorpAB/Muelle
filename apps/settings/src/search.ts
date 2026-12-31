import { isValidElement, type ReactNode } from "react";
import type { Cards, Setting, SettingProps } from "./pages/page";
import { type PartId, PART_IDS, placeOf } from "./topics";

const split = (text: string) => text.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];

/** Whether each typed word begins a word of `text`. */
export function matches(query: string, text: string): boolean {
  const typed = split(query);
  const words = split(text);
  return typed.length > 0 && typed.every((start) => words.some((word) => word.startsWith(start)));
}

/** Everything a setting says of itself: names, hints, choices and buttons. */
function wordsOf(node: ReactNode): string {
  if (typeof node === "string") return node;
  if (Array.isArray(node)) return node.map(wordsOf).join(" ");
  if (!isValidElement<SettingProps>(node)) return "";
  const { label, hint, options = [], children } = node.props;
  return [label, hint, ...options.flatMap((option) => [option.label, option.hint, option.detail]), wordsOf(children)]
    .filter(Boolean).join(" ");
}

export interface Found {
  part: PartId;
  settings: readonly Setting[];
}

/**
 * The settings `query` names, place by place. One that is folded away comes
 * with the last one before it that is not: what it hangs on.
 */
export function find(query: string, pageOf: (part: PartId) => Cards): Found[] {
  return PART_IDS.flatMap((part) => {
    const page = pageOf(part).flat();
    const kept = new Set<Setting>();
    let shown: Setting | undefined;
    for (const setting of page) {
      if (setting.props.open !== false) shown = setting;
      // Without a name of its own it only leads the way to what follows it.
      if (!setting.props.label || !matches(query, `${placeOf(part)} ${wordsOf(setting)}`)) continue;
      if (shown) kept.add(shown);
      kept.add(setting);
    }
    return kept.size ? [{ part, settings: page.filter((setting) => kept.has(setting)) }] : [];
  });
}
