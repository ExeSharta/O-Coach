import { createContext, useContext } from "react";
import type { SkillQuery } from "./bindings/SkillQuery";

export type Route =
  | { page: "library"; md5?: string }
  | { page: "report"; scoreId?: string }
  | { page: "replay"; scoreId?: string; atMs?: number }
  | { page: "weakness" }
  | { page: "progress" }
  | { page: "skills"; query?: SkillQuery; similarTo?: string }
  | { page: "sessions" }
  | { page: "settings" };

export const NavCtx = createContext<(r: Route) => void>(() => {});
export const useNav = () => useContext(NavCtx);

export const emptySkillQuery = (): SkillQuery => ({ skill: null, stars_min: null, stars_max: null, bpm_min: null, bpm_max: null, mods: null, tags: [], auto: false, page: { cursor: null, limit: 30 } });
