/** History's filters, in the order they show; `all` is the default and stays out of the link. */
export const HISTORY_FILTERS = ["all", "imported", "requests", "problems"] as const
export type HistoryFilter = (typeof HISTORY_FILTERS)[number]
