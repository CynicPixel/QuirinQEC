//! Web-based GUI server for Quirin circuit optimizer
//!
//! Run with: cargo run --bin web_server
//! Then open: http://localhost:8080

use actix_web::{web, App, HttpResponse, HttpServer, middleware};
use actix_cors::Cors;
use actix_files::Files;
use serde::{Deserialize, Serialize};
use quirin::*;
use quirin::instrumentation::{capture_telemetry, capture_stage1, capture_stage2};
use quirin::export::{build_result, build_result_full, build_stage2_result, OptimizationResult, Stage2Result};

#[derive(Debug, Deserialize)]
struct OptimizeRequest {
    quirk_json: String,
    iterations: Option<usize>,
}

#[derive(Debug, Serialize)]
struct OptimizeResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<OptimizationResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct Stage2Response {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Stage2Result>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Full pipeline (Stage 1 + Stage 2). Backwards-compatible `/api/optimize`.
async fn optimize_circuit_handler(req: web::Json<OptimizeRequest>) -> HttpResponse {
    let iterations = req.iterations.unwrap_or(20);

    let circuit = match parse_quirk_json(&req.quirk_json) {
        Ok(c) => c,
        Err(e) => {
            return HttpResponse::Ok().json(OptimizeResponse {
                success: false,
                result: None,
                error: Some(format!("Parse error: {}", e)),
            });
        }
    };

    let (after_egg, optimized, telemetry) = capture_telemetry(&circuit, iterations);
    let result = build_result_full(&circuit, &after_egg, &optimized, telemetry, iterations);

    HttpResponse::Ok().json(OptimizeResponse {
        success: true,
        result: Some(result),
        error: None,
    })
}

/// Stage 1 only: egg equality saturation. Returns the post-egg circuit and
/// saturation telemetry. The frontend feeds the output Quirk JSON into
/// `/api/optimize/stage2` to run the second stage.
async fn optimize_stage1_handler(req: web::Json<OptimizeRequest>) -> HttpResponse {
    let iterations = req.iterations.unwrap_or(20);

    let circuit = match parse_quirk_json(&req.quirk_json) {
        Ok(c) => c,
        Err(e) => {
            return HttpResponse::Ok().json(OptimizeResponse {
                success: false,
                result: None,
                error: Some(format!("Parse error: {}", e)),
            });
        }
    };

    let (after_egg, telemetry) = capture_stage1(&circuit, iterations);
    let result = build_result(&circuit, &after_egg, telemetry, iterations);

    HttpResponse::Ok().json(OptimizeResponse {
        success: true,
        result: Some(result),
        error: None,
    })
}

/// Stage 2 only: commutation grouping + GF(2) synthesis. Input is a circuit
/// that has already been through Stage 1, encoded as Quirk JSON.
async fn optimize_stage2_handler(req: web::Json<OptimizeRequest>) -> HttpResponse {
    let circuit = match parse_quirk_json(&req.quirk_json) {
        Ok(c) => c,
        Err(e) => {
            return HttpResponse::Ok().json(Stage2Response {
                success: false,
                result: None,
                error: Some(format!("Parse error: {}", e)),
            });
        }
    };

    let (optimized, stage2_telemetry) = capture_stage2(&circuit);
    let result = build_stage2_result(&circuit, &optimized, stage2_telemetry);

    HttpResponse::Ok().json(Stage2Response {
        success: true,
        result: Some(result),
        error: None,
    })
}

async fn health_check() -> HttpResponse {
    HttpResponse::Ok().json(serde_json::json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "service": "Quirin Quantum Circuit Optimizer"
    }))
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    println!("╔══════════════════════════════════════════════════════╗");
    println!("║     Quirin Web GUI - Quantum Circuit Optimizer      ║");
    println!("╚══════════════════════════════════════════════════════╝\n");
    println!("🌐 Starting web server...");
    println!("📡 Server will be available at: http://localhost:8080");
    println!("📄 Open your browser to see the GUI\n");
    println!("Press Ctrl+C to stop the server");
    println!("─────────────────────────────────────────────────────\n");

    HttpServer::new(|| {
        let cors = Cors::permissive();

        App::new()
            .wrap(cors)
            .wrap(middleware::Logger::default())
            .route("/api/optimize", web::post().to(optimize_circuit_handler))
            .route("/api/optimize/stage1", web::post().to(optimize_stage1_handler))
            .route("/api/optimize/stage2", web::post().to(optimize_stage2_handler))
            .route("/api/health", web::get().to(health_check))
            .service(Files::new("/", "./static").index_file("index.html"))
    })
    .bind(("127.0.0.1", 8080))?
    .run()
    .await
}
