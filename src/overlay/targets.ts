import { type MechanicCounter, type OpponentHandCard } from "../types/tracker";

export type HoverMeta =
  | {
      kind: "card";
      cardId: string;
      name: string;
      cost: number;
      text: string;
      isHandCard?: boolean;
      discoverOwner?: "player" | "opponent";
    }
  | {
      kind: "oppHand";
      hand: OpponentHandCard;
    }
  | {
      kind: "counter";
      counter: MechanicCounter;
    };

export type HoverItem = HoverMeta & { rect: DOMRect; targetKey?: string };

export interface OverlayTargets {
  registerTarget: (key: string, meta: HoverMeta) => (el: HTMLElement | null) => void;
  registerInteractiveTarget: (key: string) => (el: HTMLElement | null) => void;
  registerScrollContainer: (key: string) => (el: HTMLElement | null) => void;
}

export const ORIGIN_META: Record<string, { short: string; label: string }> = {
  COIN: { short: "C", label: "幸运币" },
  GENERATED: { short: "G", label: "衍生获得" },
  MULLIGAN: { short: "M", label: "起手保留" },
  BOUNCED: { short: "B", label: "战场回手" },
  COPIED: { short: "CP", label: "复制获得" },
  DRAW: { short: "·", label: "正常抽取" },
};
