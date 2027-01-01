/**
 * @docs ARCHITECTURE:Infrastructure
 *
 * ### AI Context Alignment
 * - **Subsystem**: System Constants / default_roles
 * - **Primary Entrypoints**: `DEFAULT_ROLE_ACTIONS`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Lightweight production role defaults kept decoupled from test-only mock agent fixtures.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

export const DEFAULT_ROLE_ACTIONS: Record<string, { skills: string[]; workflows: string[] }> = {
    'CEO': {
        skills: ['deep_research', 'system_audit', 'fetch_url', 'issue_alpha_directive', 'architecture'],
        workflows: ['/deploy', '/emergency-shutdown', '/handoff', '/deep-analysis', '/orchestrate']
    },
    'COO': {
        skills: ['schedule_meeting', 'task_prioritization'],
        workflows: ['/resource-allocation', '/status']
    },
    'CTO': {
        skills: ['code_review', 'debug', 'git_push', 'fetch_url', 'code-review-graph', 'simplify-code', 'rust-pro', 'nextjs-react-expert', 'architecture'],
        workflows: ['/architecture-review', '/incident-response', '/refactor', '/create', '/enhance', '/debug']
    },
    'CMO': {
        skills: ['copywriting', 'seo_analysis'],
        workflows: ['/campaign-launch', '/market-trend-analysis']
    },
    'CRO': {
        skills: ['lead_qualification', 'update_crm'],
        workflows: ['/quarterly-forecasting', '/client-onboarding']
    },
    'Product Lead': {
        skills: ['user_interview', 'write_spec', 'plan-writing'],
        workflows: ['/sprint-planning', '/feature-roadmap', '/plan']
    },
    'DevOps': {
        skills: ['check_server_health', 'view_logs', 'server-management', 'deployment-procedures'],
        workflows: ['/pipeline-optimization', '/database-migration', '/deploy']
    },
    'Backend Dev': {
        skills: ['api_test', 'database_query', 'nodejs-best-practices', 'python-patterns', 'database-design', 'simplify-code'],
        workflows: ['/refactor-microservice', '/api-documentation', '/refactor', '/debug']
    },
    'Design Lead': {
        skills: ['generate_image', 'ui_audit', 'frontend-design', 'tailwind-patterns'],
        workflows: ['/design-system-update', '/usability-testing', '/ui-ux-pro-max']
    },
    'Support Lead': {
        skills: ['ticket_triage', 'knowledge_base_search'],
        workflows: ['/customer-incident-review', '/support-training']
    },
    'Security Auditor': {
        skills: ['scan_vulnerabilities', 'code_audit', 'fetch_url', 'vulnerability-scanner', 'red-team-tactics', 'pii-redaction'],
        workflows: ['/security-audit', '/compliance-check', '/audit', '/adversary']
    },
    'Product Manager': {
        skills: ['write_spec', 'analyze_feedback', 'plan-writing'],
        workflows: ['/sprint-planning', '/product-sync', '/plan']
    },
    'Designer': {
        skills: ['generate_image', 'figma_sync', 'web-design-guidelines'],
        workflows: ['/design-system-update', '/prototype-review']
    },
    'Researcher': {
        skills: ['market_research', 'data_analysis', 'fetch_url', 'explorer-scout', 'smb-data-ingestion'],
        workflows: ['/user-feedback-analysis', '/github_scout', '/codify']
    },
    'Copywriter': {
        skills: ['copywriting', 'edit_content', 'documentation-templates', 'digital-twin-voice'],
        workflows: ['/campaign-launch', '/newsletter-draft', '/report']
    },
    'Social Media': {
        skills: ['post_update', 'monitor_mentions'],
        workflows: ['/social-strategy', '/engagement-report']
    },
    'SEO Specialist': {
        skills: ['seo_analysis', 'keyword_research', 'seo-fundamentals'],
        workflows: ['/market-trend-analysis', '/search-optimization']
    },
    'Sales Rep': {
        skills: ['lead_qualification', 'cold_call'],
        workflows: ['/quarterly-forecasting', '/pipeline-management']
    },
    'HR Manager': {
        skills: ['employee_onboarding', 'conflict_resolution'],
        workflows: ['/policy-review', '/team-building']
    },
    'Finance Analyst': {
        skills: ['analyze_budget', 'expense_tracking'],
        workflows: ['/finance-review', '/burn-rate-forecast']
    },
    'Legal Advisor': {
        skills: ['contract_review', 'risk_analysis'],
        workflows: ['/risk-assessment', '/legal-filing']
    },
    'Support Agent': {
        skills: ['ticket_triage', 'customer_chat'],
        workflows: ['/customer-incident-review', '/feedback-collection']
    },
    'Quality Auditor': {
        skills: ['code_audit', 'system_audit', 'unit_testing', 'vulnerability-scanner', 'lint-and-validate', 'verify-changes'],
        workflows: ['/compliance-check', '/security-audit', '/quality-gate-review', '/audit', '/test']
    }
};
