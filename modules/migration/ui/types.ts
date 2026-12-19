/** The preview the engine stores for a migration manifest (modules/orchestration/migration_plan.rs, camelCase). Read only in M1. */
export type MigrationSection="department"|"coordinator"|"agents"|"instructions"|"skills"|"flow";
export type MigrationAction="create"|"reuse"|"update"|"set"|"noop"|"conflict";
export type MigrationVerdict="blocked"|"incomplete"|"operational_with_gaps"|"operational_with_manual_items"|"operational";
export type MigrationEvidence={ref:string;quote:string};
export type MigrationItem={
  id:string;section:MigrationSection;kind:string;action:MigrationAction;title:string;
  text?:string;before?:string;evidence:MigrationEvidence[];inferred:boolean;selectable:boolean;defaultSelected:boolean;
  dependsOn:string[];provides?:"coordinator"|"agent"|"flow";problems:string[];flags:string[];meta:unknown;
};
export type MigrationWarning={code:string;about?:string;args:string[]};
export type MigrationGap={about:string;what:string;severity:"blocking"|"info"};
export type MigrationAssumption={about:string;what:string};
export type MigrationManual={agentRef?:string|null;kind:string;blocking:boolean;note:string};
export type MigrationReadiness={verdict:MigrationVerdict;missing:string[]};
export type MigrationPlan={
  planHash:string;source:{tool?:string;label?:string}&Record<string,unknown>;objective?:string|null;
  departmentId:string|null;departmentName:string;willCreateDepartment:boolean;
  items:MigrationItem[];gaps:MigrationGap[];assumptions:MigrationAssumption[];manual:MigrationManual[];warnings:MigrationWarning[];
  limits:{changes:number;maxChanges:number;textChars:number;maxTextChars:number};readiness:MigrationReadiness;wouldBeNoop:boolean;
};
export type MigrationApplyResult={batchId:string;departmentId:string;applied:number;readiness:MigrationReadiness;savedNotVerified:boolean;gaps:MigrationGap[];manual:MigrationManual[];assumptions:MigrationAssumption[]};
/** `applying`: an Apply started; with `interrupted` it waits for the user's decision in the department's settings. `applied`: saved, not yet closed. */
export type MigrationPreview={id:string;tokenName:string;departmentId:string|null;departmentName:string;planHash:string;createdAt:number;status:"pending"|"applying"|"applied";interrupted:boolean;createdDepartment:boolean;result:MigrationApplyResult|null;plan:MigrationPlan};
