use laravel::http::{Json, Response, StatusCode};
use laravel::model::create;
use laravel::routing::Params;
use serde_json::{Value, json};

use crate::models::User;

pub async fn index() -> laravel::Result<Json<Value>> {
    let users = User::all().await?;
    Ok(Json(json!({ "data": users })))
}

pub async fn show(Params(id): Params<u64>) -> laravel::Result<Json<User>> {
    match User::find(id).await? {
        Some(user) => Ok(Json(user)),
        None => laravel::abort!(404),
    }
}

pub async fn store(Json(input): Json<Value>) -> laravel::Result<Response> {
    let text = |name: &str| input[name].as_str().filter(|text| !text.is_empty());
    let (Some(name), Some(email), Some(password)) = (text("name"), text("email"), text("password"))
    else {
        return Ok(Response::new((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "message": "The name, email and password fields are required.",
                "errors": { "name": ["The name field is required."] },
            })),
        )));
    };
    let user = create!(User { name, email, password }).await?;
    let location = format!("/api/users/{}", user.id);
    Ok(Response::new((StatusCode::CREATED, Json(user))).with_header("location", location))
}

pub async fn destroy(Params(id): Params<u64>) -> laravel::Result<StatusCode> {
    match User::find(id).await? {
        Some(user) => {
            user.delete().await?;
            Ok(StatusCode::NO_CONTENT)
        }
        None => laravel::abort!(404),
    }
}
