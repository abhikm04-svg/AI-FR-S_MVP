/// <reference types="node" />
/** The live test's servers: the same as the browser tests', over the real services. */
import { start } from "../globalSetup";

export default () => start(true);
