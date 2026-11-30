// Chart colours for the dark UI, validated against the panel surface #232d40
// (dataviz skill validator: categorical order passes lightness, chroma, adjacent CVD
// ΔE ≥ 10.1, normal-vision ΔE ≥ 21.1, contrast ≥ 3:1; the heat ramp passes as ordinal).

/** Categorical slots in fixed order, never cycled: a 9th category folds into "Other". */
export const SERIES = ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"];
export const OTHER = "#5b6578";
/** Single-series bars (the UI accent; ≥ 3:1 on the surface) and their hover step. */
export const BAR = "#6f8bb3";
export const BAR_HOVER = "#8fb0db";
/** Calendar: time played per day, light → strong (one hue, monotone, light end ≥ 2:1). */
export const HEAT = ["#2a62b0", "#3d82d6", "#5fa2ee", "#9ac6f6"];
/** Calendar markers: shape differs too (▲ started, ● finished), so colour is never alone. */
export const STARTED = "#e76624";
export const FINISHED = "#00a888";
