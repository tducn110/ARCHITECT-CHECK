// PROPOSED only. No graph database was installed, populated, or queried.
CREATE CONSTRAINT principal_identity IF NOT EXISTS
FOR (principal:Principal) REQUIRE principal.subject_id IS UNIQUE;
CREATE CONSTRAINT role_identity IF NOT EXISTS
FOR (role:Role) REQUIRE role.role_id IS UNIQUE;
CREATE CONSTRAINT resource_identity IF NOT EXISTS
FOR (resource:Resource) REQUIRE resource.resource_id IS UNIQUE;
// HAS_ROLE: Principal -> Role; GRANTS: Role -> Resource with action/scope/policy_version.
// PARENT: Resource -> Resource. Scope and edge direction are part of the policy contract.
// Authorization must deny unknown actions, missing principals and graph failures.
