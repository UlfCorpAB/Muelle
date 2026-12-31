import type { ReactNode } from "react";
import type { TopicId } from "./topics";

/**
 * A line drawing for each topic, on a 24 by 24 grid and with its middle in the
 * grid's. They take the colour of the text beside them.
 */
const DRAWINGS: Record<TopicId, ReactNode> = {
  // The dock itself, with its icons.
  dock: <><rect x="2.5" y="6.5" width="19" height="11" rx="3.8" />
    <g className="solid"><rect x="5.9" y="10.4" width="3.2" height="3.2" rx=".9" /><rect x="10.4" y="10.4" width="3.2" height="3.2" rx=".9" /><rect x="14.9" y="10.4" width="3.2" height="3.2" rx=".9" /></g></>,
  // Its four squares, as on the dock.
  start: <><rect x="3.5" y="3.5" width="7.2" height="7.2" rx="2" /><rect x="13.3" y="3.5" width="7.2" height="7.2" rx="2" />
    <rect x="3.5" y="13.3" width="7.2" height="7.2" rx="2" /><rect x="13.3" y="13.3" width="7.2" height="7.2" rx="2" /></>,
  // A paw.
  mascot: <><path d="M12 11.6c-2.9 0-5.5 3.2-5.5 5.8 0 1.7 1.2 2.7 2.7 2.7 1.1 0 1.8-.5 2.8-.5s1.7.5 2.8.5c1.5 0 2.7-1 2.7-2.7 0-2.6-2.6-5.8-5.5-5.8Z" />
    <g className="solid"><ellipse cx="4.6" cy="11.2" rx="1.8" ry="2.3" /><ellipse cx="9.2" cy="6.2" rx="1.8" ry="2.3" /><ellipse cx="14.8" cy="6.2" rx="1.8" ry="2.3" /><ellipse cx="19.4" cy="11.2" rx="1.8" ry="2.3" /></g></>,
  // The sun coming out from behind a cloud.
  weather: <g transform="translate(-.2 .4)"><path d="M6.3 20.6h8.2a3.7 3.7 0 0 0 .5-7.4 5 5 0 0 0-9.6-.4 3.95 3.95 0 0 0 .9 7.8Z" />
    <path d="M11.9 7a4 4 0 0 1 6 5.2M14.9 2.6v1.3M20.1 4.8l-.9.9M22 9.7h-1.2" /></g>,
  // A display with the notch hanging from its edge.
  notch: <><rect x="2.5" y="4.5" width="19" height="15" rx="3.2" /><path className="solid" d="M7.6 4.5h8.8v1.6a2.3 2.3 0 0 1-2.3 2.3H9.9a2.3 2.3 0 0 1-2.3-2.3Z" /></>,
  music: <><path d="M9.2 17.6V6.3l10.9-2.4v11.3" /><circle cx="6.5" cy="17.6" r="2.7" /><circle cx="17.4" cy="15.2" r="2.7" /></>,
  clocks: <><circle cx="12" cy="12" r="8.8" /><path d="M12 6.8V12l3.3 2.1" /></>,
  // A pane, with the light on it.
  glass: <><rect x="3.3" y="3.3" width="17.4" height="17.4" rx="4.6" /><path d="m7.6 12.2 4.6-4.6M9.4 16.8l7.4-7.4" /></>,
  wallpaper: <><rect x="2.7" y="4.2" width="18.6" height="15.6" rx="3.2" /><circle cx="8" cy="9.2" r="1.5" />
    <path d="m3.2 17.3 4.3-3.8a1.6 1.6 0 0 1 2.1 0l2.5 2.2 3.4-3.7a1.6 1.6 0 0 1 2.3 0l3.4 3.6" /></>,
  // One behind the other.
  windows: <><rect x="2.8" y="8.6" width="13.4" height="11.2" rx="2.6" /><path d="M2.8 12.3h13.4M7.8 8.6V6.8a2.6 2.6 0 0 1 2.6-2.6h8.2a2.6 2.6 0 0 1 2.6 2.6v6a2.6 2.6 0 0 1-2.6 2.6h-2.4" /></>,
  // The lotus of its own icon.
  muelle: <><path d="M12 20.2c-3.9-4.5-4.8-11.6 0-16.4 4.8 4.8 3.9 11.9 0 16.4Z" />
    <path d="M7.9 8.8a8.6 8.6 0 0 0-5.4.4c.6 4.7 5.3 8.9 9.5 11 4.2-2.1 8.9-6.3 9.5-11a8.6 8.6 0 0 0-5.4-.4" /></>,
};

export function TopicIcon({ topic }: { topic: TopicId }) {
  return <svg className="topic-icon" viewBox="0 0 24 24" aria-hidden="true">{DRAWINGS[topic]}</svg>;
}
