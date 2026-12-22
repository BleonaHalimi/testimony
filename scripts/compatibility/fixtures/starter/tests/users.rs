use laravel::testing::prelude::*;

#[laravel::test]
async fn a_user_can_be_created_listed_shown_and_deleted(app: Application) {
    let created = app
        .post("/api/users")
        .json(json!({ "name": "Ada Lovelace", "email": "ada@example.com", "password": "correct-horse-battery" }))
        .await;
    created.assert_created();
    let id = created.json()["id"].as_u64().unwrap();

    app.get("/api/users").await.assert_ok();
    app.get(format!("/api/users/{id}"))
        .await
        .assert_ok()
        .assert_json(json!({ "name": "Ada Lovelace" }));
    app.delete(format!("/api/users/{id}"))
        .await
        .assert_no_content();
    app.get(format!("/api/users/{id}"))
        .header("accept", "application/json")
        .await
        .assert_status(404);
}

#[laravel::test]
async fn a_user_needs_a_name(app: Application) {
    app.post("/api/users")
        .json(json!({ "email": "ada@example.com", "password": "correct-horse-battery" }))
        .await
        .assert_status(422);
}
