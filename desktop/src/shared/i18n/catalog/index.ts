import type { Catalog } from "../index";
import api from "./api";
import employee from "./employee";
import main from "./main";
import shared from "./shared";
import staffUi from "./staffUi";
import ui from "./ui";
import updates from "./updates";
import apiFr from "./fr/api";
import employeeFr from "./fr/employee";
import mainFr from "./fr/main";
import sharedFr from "./fr/shared";
import staffUiFr from "./fr/staffUi";
import uiFr from "./fr/ui";
import updatesFr from "./fr/updates";
import providers from "./providers";
import providersFr from "./fr/providers";
import computer from "./computer";
import computerFr from "./fr/computer";
import agent from "./agent";
import agentFr from "./fr/agent";

// English and French for every Vietnamese UI text, split by where the text lives (renderer, main process, shared
// rules, agent API). A key may appear in more than one part only with the same translation.
export const CATALOG_PARTS: Record<string, Catalog> = { shared, main, api, ui, updates, employee, staffUi, providers, computer, agent };
export const CATALOG: Catalog = Object.assign(Object.create(null) as Catalog, shared, main, api, ui, updates, employee, staffUi, providers, computer, agent);
export const CATALOG_FR_PARTS: Record<string, Catalog> = {
  shared: sharedFr,
  main: mainFr,
  api: apiFr,
  ui: uiFr,
  updates: updatesFr,
  employee: employeeFr,
  staffUi: staffUiFr,
  providers: providersFr,
  computer: computerFr,
  agent: agentFr,
};
/** French catalog; English is the fallback for any key without a French entry. */
export const CATALOG_FR: Catalog = Object.assign(
  Object.create(null) as Catalog,
  CATALOG,
  sharedFr,
  mainFr,
  apiFr,
  uiFr,
  updatesFr,
  employeeFr,
  staffUiFr,
  providers,
  providersFr,
  computer,
  computerFr,
  agent,
  agentFr,
);
