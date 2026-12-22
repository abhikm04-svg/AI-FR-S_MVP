import type { AssetMetrics } from "./apiClient";
import { assetClassLabel } from "./format";

const FALLBACK_CATEGORY = "Other";

export interface CategoryGroup {
  key: string;
  label: string;
  items: AssetMetrics[];
}

/** Groups by instrument type and asset class, in first-seen order. `goal_score` is a
 * percentile within an asset class, so a liquid fund and an equity fund must never share a
 * ranking. Sessions checkpointed before these fields existed fall back to "Other" / no class. */
export function groupByTypeAndClass(metrics: AssetMetrics[]): CategoryGroup[] {
  const groups = new Map<string, CategoryGroup>();
  for (const m of metrics) {
    const type = m.instrument_type ?? FALLBACK_CATEGORY;
    const key = `${type}|${m.asset_class ?? ""}`;
    let group = groups.get(key);
    if (!group) {
      const label = m.asset_class ? `${type} · ${assetClassLabel(m.asset_class)}` : type;
      group = { key, label, items: [] };
      groups.set(key, group);
    }
    group.items.push(m);
  }
  return Array.from(groups.values());
}
