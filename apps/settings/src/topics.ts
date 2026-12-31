import { texts as t } from "./i18n";

/** What Settings is about: mostly things on the desktop, which its picture shows. */
export type TopicId =
  | "dock" | "start" | "mascot" | "weather" | "notch" | "music" | "clocks" | "glass" | "wallpaper" | "windows" | "muelle";

/** What shows at once: a topic, or one of its tabs. The first tab goes by the topic's own id. */
export type PartId = TopicId | "behavior" | "items" | "contents" | "numerals" | "placement";

interface Topic {
  name: string;
  /** Its tabs, for one with more than fits at once. */
  tabs?: readonly (readonly [PartId, string])[];
}

/** In the order of the list. */
export const TOPICS: Record<TopicId, Topic> = {
  dock: { name: t.dock, tabs: [["dock", t.tabLook], ["behavior", t.tabBehavior], ["items", t.tabItems]] },
  start: { name: t.topicStart },
  mascot: { name: t.mascot },
  weather: { name: t.weatherTitle },
  notch: { name: t.menuBar, tabs: [["notch", t.tabLook], ["contents", t.tabContents]] },
  music: { name: t.topicMusic },
  clocks: { name: t.topicClocks, tabs: [["clocks", t.tabStyle], ["numerals", t.tabNumerals], ["placement", t.tabPlacement]] },
  glass: { name: t.topicGlass },
  wallpaper: { name: t.topicWallpaper },
  windows: { name: t.windows },
  muelle: { name: t.topicMuelle },
};

export const TOPIC_IDS = Object.keys(TOPICS) as TopicId[];

export const partsOf = (topic: TopicId): readonly PartId[] => TOPICS[topic].tabs?.map(([part]) => part) ?? [topic];

export const PART_IDS = TOPIC_IDS.flatMap(partsOf);

export const topicOf = (part: PartId): TopicId => TOPIC_IDS.find((topic) => partsOf(topic).includes(part))!;

/** "Dock › Look", or only "Mascot". */
export function placeOf(part: PartId): string {
  const { name, tabs } = TOPICS[topicOf(part)];
  const tab = tabs?.find(([id]) => id === part)?.[1];
  return tab ? `${name} › ${tab}` : name;
}
