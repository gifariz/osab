import { applyGridTable, type GridTableEdit } from "../model/ops/settings";
import { applyStoryTable, type StoryEdit, type StoryRow } from "../model/stories";
import { defineCommand } from "./command";

export const editStoryGrid = defineCommand("analysis", (edit, table: StoryRow[] | null, grid: GridTableEdit | null): StoryEdit | null | false => {
  if (!table && !grid) return null;
  let storyEdit: StoryEdit | null = null;
  const done = edit((m) => {
    let out = m;
    if (table) {
      storyEdit = applyStoryTable(out, table);
      out = storyEdit.model;
    }
    if (grid) out = applyGridTable(out, grid, storyEdit?.storyNames);
    return out;
  });
  return done ? storyEdit : false;
});
