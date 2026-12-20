use murmur_protocol::{HealthResponse, HealthStatus};
use murmur_tests::Setup;
use sqlx::PgPool;

#[sqlx::test(migrations = false)]
async fn both_services_report_ok(db: PgPool) {
    let murmur = Setup::new(db).start().await;

    for (addr, service) in [(&murmur.api, "api"), (&murmur.gateway, "gateway")] {
        let response = murmur
            .http
            .get(format!("http://{addr}/health"))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
        let health: HealthResponse = response.json().await.unwrap();
        assert_eq!(health.status, HealthStatus::Ok);
        assert_eq!(health.service, service);
    }
}
