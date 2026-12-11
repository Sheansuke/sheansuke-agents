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
