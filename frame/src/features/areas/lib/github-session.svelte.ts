import { GithubSession } from "$domain/github";
import { holder } from "./held";
import { use } from "./sessions.svelte";

const github = holder((profile) => new GithubSession(profile));

/** The profile's GitHub connection, shared by every area's connections while one is open. */
export const useGithub = () => use(github);
