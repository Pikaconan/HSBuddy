// Pure helpers for per-counter enable/disable management.
// `disabledCounters` is a blacklist: an id present here is hidden; anything
// absent stays enabled (new counters default to enabled automatically).
import type { CounterDefinition, MechanicCounter } from "../types/tracker";

function cleanDisabled(disabledCounters: string[] | null | undefined): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  for (const raw of disabledCounters ?? []) {
    const id = String(raw ?? "").trim();
    if (!id || seen.has(id)) continue;
    seen.add(id);
    out.push(id);
  }
  return out;
}

/** Drop unknown/duplicate/blank ids, preserving order, using the authority catalog. */
export function normalizeDisabledCounters(
  disabledCounters: string[] | null | undefined,
  definitions: Pick<CounterDefinition, "id">[]
): string[] {
  const known = new Set(definitions.map((d) => d.id));
  return cleanDisabled(disabledCounters).filter((id) => known.has(id));
}

/** Filter runtime counters by the disabled blacklist, preserving original order. */
export function filterEnabledCounters(
  counters: MechanicCounter[],
  disabledCounters: string[] | null | undefined
): MechanicCounter[] {
  const disabled = new Set(cleanDisabled(disabledCounters));
  if (disabled.size === 0) return counters;
  return counters.filter((counter) => !disabled.has(counter.id));
}

/** Toggle one counter id in the blacklist (present => remove; absent => add). */
export function toggleCounterId(
  disabledCounters: string[] | null | undefined,
  id: string
): string[] {
  const target = String(id ?? "").trim();
  if (!target) return cleanDisabled(disabledCounters);
  const base = cleanDisabled(disabledCounters);
  if (base.includes(target)) return base.filter((x) => x !== target);
  return [...base, target];
}

/** Explicitly enable or disable a single counter id. */
export function setCounterEnabled(
  disabledCounters: string[] | null | undefined,
  id: string,
  enabled: boolean
): string[] {
  const target = String(id ?? "").trim();
  const base = cleanDisabled(disabledCounters);
  if (!target) return base;
  if (enabled) return base.filter((x) => x !== target);
  return base.includes(target) ? base : [...base, target];
}

/** Enable or disable all ids in a category (e.g. 「本组全开 / 本组全关」). */
export function setCategoryCountersEnabled(
  disabledCounters: string[] | null | undefined,
  categoryIds: string[],
  enabled: boolean
): string[] {
  const remove = new Set(categoryIds);
  const base = cleanDisabled(disabledCounters);
  if (enabled) return base.filter((id) => !remove.has(id));
  const out = [...base];
  for (const id of categoryIds) {
    if (id && !out.includes(id)) out.push(id);
  }
  return out;
}

/** Count enabled counters given catalog definitions + blacklist. */
export function countEnabledCounters(
  definitions: Pick<CounterDefinition, "id">[],
  disabledCounters: string[] | null | undefined
): number {
  const disabled = new Set(cleanDisabled(disabledCounters));
  let enabled = 0;
  for (const def of definitions) {
    if (!disabled.has(def.id)) enabled += 1;
  }
  return enabled;
}

/** Group catalog definitions by category preserving catalog order. */
export interface CounterCategoryGroup {
  key: string;
  label: string;
  definitions: CounterDefinition[];
}

export function groupCounterDefinitions(
  definitions: CounterDefinition[]
): CounterCategoryGroup[] {
  const groups: CounterCategoryGroup[] = [];
  const byKey = new Map<string, CounterCategoryGroup>();
  for (const def of definitions) {
    let group = byKey.get(def.category);
    if (!group) {
      group = { key: def.category, label: def.categoryLabel, definitions: [] };
      byKey.set(def.category, group);
      groups.push(group);
    }
    group.definitions.push(def);
  }
  return groups;
}

/** Match a counter definition against a free-text query. */
export function matchesCounterQuery(def: CounterDefinition, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  const haystack = [def.label, def.description, def.categoryLabel, def.category, def.id]
    .join(" ")
    .toLowerCase();
  return q.split(/\s+/).every((word) => haystack.includes(word));
}
