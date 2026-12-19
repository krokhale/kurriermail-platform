import "server-only";
import { createWorkspaces } from "@kurrier/workspaces";
import { productDatabase } from "./database";
export const workspaceServices = () => createWorkspaces(productDatabase());
