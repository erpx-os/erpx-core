//! Native Finance intercompany commands (group entity, transactions,
//! document pairs).
pub use crate::adapters::intercompany_command::{
    GroupEntityCommandResult, GroupEntityInput, IntercompanyCommandActor, IntercompanyCommandFacts,
    IntercompanyCommandResult, IntercompanyDecideParams, IntercompanyDecisionInput,
    IntercompanyPairCommandResult, IntercompanyPairDecideParams, IntercompanyPairInput,
    IntercompanyPairSideInput, IntercompanyTransactionInput,
    PreparedGroupEntity, PreparedIntercompanyCreate, PreparedIntercompanyDecision,
    PreparedIntercompanyPair, TransitionRule, create_group_entity, create_intercompany,
    decide_intercompany, decide_intercompany_pair, lock_intercompany_command_sources,
    prepare_intercompany_pair, validate_group_entity_input, validate_intercompany_create_input,
    validate_intercompany_decision_input, validate_pair_decision_input, validate_pair_input,
};
