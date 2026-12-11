/** Same shapes as modules/git/backend.rs (camelCase JSON). A refusal is a Problem: its `code` is the Rust `Problem.code`. */
export type Problem={code:string;detail?:string;keys?:string[]};
export type Head={branch?:string;detached:boolean;shortOid?:string;unborn:boolean};
export type Counts={staged:number;unstaged:number;untracked:number;conflicts:number};
export type Source={key:string;label:string;scope:string};
export type Operation="merge"|"rebase"|"cherryPick"|"revert"|"bisect";
export type RepoCard={id:string;name:string;root:string;sources:Source[];limited:boolean;state:"ok"|"blocked"|"error";problem?:Problem;head:Head;localBranches:string[];upstream?:string;ahead?:number;behind?:number;operation?:Operation;worktreeOf?:string;counts:Counts;truncated:boolean};
export type Worktree={id:string;repoId:string;repoName:string;name:string;path:string;branch?:string;detached:boolean;locked:boolean;prunable:boolean};
export type Overview={git:{available:boolean;version:string;problem?:Problem};repos:RepoCard[];worktrees:Worktree[];withoutGit:{key:string;label:string}[];omitted:number;generatedAt:number};
export type ChangeStatus="modified"|"added"|"deleted"|"typeChanged"|"conflict";
export type Change={path:string;status:ChangeStatus;submodule?:boolean;symlink?:boolean;sensitive?:boolean;invalidName?:boolean;dir?:boolean};
export type Detail=RepoCard&{staged:Change[];unstaged:Change[];untracked:Change[];conflicts:Change[];generatedAt:number};
export type DiffKind="text"|"binary"|"tooBig"|"sensitive"|"submodule"|"conflict"|"folder"|"symlink"|"invalidName";
export type Diff={kind:DiffKind;text:string;truncated:boolean;added:number;removed:number;size?:number;generatedAt:number};
export type Side="staged"|"unstaged"|"untracked"|"conflict";
/** What the department's agents work in: nothing selected = every assigned source ("All · department context"); a project = only that
 *  source (its main copy, the real checkout); a project and a worktree = only that worktree. Enforced by the file gate (agent-files). */
export type WorkScope={projectId:string|null;worktreeId:string|null};
/** A selectable project: a Git repository (its card id) or a folder without Git (its key). */
export type Project={id:string;name:string;git:boolean;branch?:string;detached?:boolean;path:string;state?:"ok"|"blocked"|"error"};
