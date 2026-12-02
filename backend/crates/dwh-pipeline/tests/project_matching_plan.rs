use dwh_pipeline::{Project, PROJECT_FORMAT_VERSION};
use serde_json::{json, Value};

fn document() -> Value {
    json!({
        "format_version": PROJECT_FORMAT_VERSION,
        "id": "p", "name": "Semantic catalog matching",
        "workspace": {
            "focus_query_id": "crm_products", "key_maps": [],
            "queries": [
                {"id": "crm_products", "name": "CRM", "steps": []},
                {"id": "erp_products", "name": "ERP", "steps": []}
            ]
        },
        "matching_plans": [{
            "id": "products", "name": "Products",
            "physical_plan": {
                "sourceRef": "crm_products", "targetRef": "erp_products",
                "mapKeyFields": ["crm_id"],
                "targetIdentityFields": ["erp_id"], "outputs": ["erp_id"],
                "comparisons": [], "normalization": [],
                "ambiguity": "leave_for_manual", "scope": "full",
                "semanticRevision": 1, "uiRevision": 0
            },
            "compiled_plan": {
                "version": 1, "compiler": "test",
                "context": {
                    "description": "Same product category",
                    "left": [{"name": "name"}],
                    "right": [{"name": "name"}],
                    "semantic": {"id": "catalog", "dimensions": [
                        {"id": "product", "policy": "equal", "kind": "exact", "required": true}
                    ]},
                    "bindings": [{"dimension": "product", "left": ["name"], "right": ["name"]}]
                }
            }
        }]
    })
}

#[test]
fn matching_plan_is_part_of_project_roundtrip() {
    let project = Project::from_json(&document().to_string()).expect("load project");
    assert_eq!(project.matching_plans.len(), 1);
    let disk = project.to_json_pretty().expect("save project");
    let reopened = Project::from_json(&disk).expect("reopen project");
    assert_eq!(project.matching_plans, reopened.matching_plans);
}

#[test]
fn physical_comparisons_are_not_a_second_semantic_authority() {
    let mut doc = document();
    doc["matching_plans"][0]["physical_plan"]["comparisons"] = json!([{
        "sourceField": "name", "targetField": "name", "role": "soft_signal"
    }]);
    assert!(Project::from_json(&doc.to_string()).is_err());
}

#[test]
fn compiled_semantic_plan_must_be_valid() {
    let mut doc = document();
    doc["matching_plans"][0]["compiled_plan"]["context"]["bindings"] = json!([]);
    assert!(Project::from_json(&doc.to_string()).is_err());
}

#[test]
fn project_matching_plan_must_reference_existing_queries() {
    let mut doc = document();
    doc["matching_plans"][0]["physical_plan"]["targetRef"] = json!("missing_query");
    assert!(Project::from_json(&doc.to_string()).is_err());
}

#[test]
fn two_plans_cannot_share_the_same_id() {
    let mut doc = document();
    let duplicate = doc["matching_plans"][0].clone();
    doc["matching_plans"].as_array_mut().unwrap().push(duplicate);
    assert!(Project::from_json(&doc.to_string()).is_err());
}
