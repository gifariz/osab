import { t } from "../../i18n";
import type { FrameKind, Id, Model, Vec3 } from "../../model/types";
import type { SliceCreator } from "../store";

export type Tool = "select" | "joint" | "frame" | "link" | "area" | "measure";

/** Points picked in the view for an open dialog (Move, Replicate): the dialog waits, hidden, until done. */
export interface PointPick {
  need: 1 | 2;
  points: Vec3[];
  done(points: Vec3[]): void;
}

export interface DrawProps {
  type: FrameKind;
  material: Id;
  section: Id;
  /** Area section of areas being drawn. */
  areaSection: Id;
  /** Draw Area draws openings (the "Opening" choice of the area section list). */
  opening?: boolean;
  /** Draw Link: the link property of new links ("" or absent = rigid links). */
  linkProperty?: Id;
}

export interface ToolsSlice {
  tool: Tool;
  drawProps: DrawProps;
  /** First joint of the member being drawn (Draw Frame chains from joint to joint). */
  chainStart: Id | null;
  /** Corners clicked so far while drawing an area. */
  areaCorners: Vec3[];
  /** Measure: the first point of the distance being measured. */
  measureStart: Vec3 | null;
  /** Points being picked for a dialog (it is hidden meanwhile); null when not picking. */
  pick: PointPick | null;
  setTool(tool: Tool): void;
  setMeasureStart(p: Vec3 | null): void;
  setDrawProps(patch: Partial<DrawProps>): void;
  setChainStart(id: Id | null): void;
  setAreaCorners(points: Vec3[]): void;
  /** Starts picking `need` points in the view for the open dialog; `done` gets them. */
  startPick(need: 1 | 2, done: (points: Vec3[]) => void): void;
  addPickPoint(p: Vec3): void;
  cancelPick(): void;
}

function defaultDrawProps(m: Model, current?: DrawProps): DrawProps {
  // "" (None: null objects) stays chosen once picked.
  const keep = <T extends { id: Id }>(list: T[], id: Id | undefined) => (id === "" || list.some((x) => x.id === id) ? id! : list[0]?.id ?? "");
  return {
    type: current?.type ?? "frame",
    material: keep(m.materials, current?.material),
    section: keep(m.sections, current?.section),
    areaSection: keep(m.area_sections, current?.areaSection),
    ...(current?.opening ? { opening: true } : {}),
    ...(current?.linkProperty && (m.link_properties ?? []).some((p) => p.id === current.linkProperty) ? { linkProperty: current.linkProperty } : {}),
  };
}

export const createToolsSlice = (model: Model): SliceCreator<ToolsSlice> => (set, get) => ({
    tool: "select",
    drawProps: defaultDrawProps(model),
    chainStart: null,
    areaCorners: [],
    measureStart: null,
    pick: null,

    setTool(tool) {
      // Drawing settings live on the Properties tab.
      set({ tool, chainStart: null, areaCorners: [], measureStart: null, ...(tool !== "select" && tool !== "measure" ? { leftTab: "properties" as const } : {}) });
    },

    setDrawProps(patch) {
      set({ drawProps: { ...get().drawProps, ...patch } });
    },

    setChainStart(chainStart) {
      set({ chainStart });
    },

    setMeasureStart(measureStart) {
      set({ measureStart });
    },

    setAreaCorners(areaCorners) {
      set({ areaCorners });
    },

    startPick(need, done) {
      set({ pick: { need, points: [], done }, notice: { text: t(need === 1 ? "pick.one" : "pick.first"), level: "info" } });
    },

    addPickPoint(p) {
      const pick = get().pick;
      if (!pick) return;
      const points = [...pick.points, p];
      if (points.length < pick.need) {
        set({ pick: { ...pick, points }, notice: { text: t("pick.second"), level: "info" } });
        return;
      }
      set({ pick: null, notice: null });
      pick.done(points);
    },

    cancelPick() {
      set({ pick: null, notice: null });
    },
});

export { defaultDrawProps };
