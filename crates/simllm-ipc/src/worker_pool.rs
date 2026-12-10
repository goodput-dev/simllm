use futures_util::StreamExt;
use std::pin::pin;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::info;

use crate::{IpcError, WorkerErrorType, WorkerRequest, WorkerResponse};

/// Configuration for the worker pool
#[derive(Debug, Clone)]
pub struct WorkerPoolConfig {
    pub num_workers: usize,
    pub channel_buffer: usize,
}

impl Default for WorkerPoolConfig {
    fn default() -> Self {
        Self {
            num_workers: num_cpus(),
            channel_buffer: 1024,
        }
    }
}

fn num_cpus() -> usize {
    std::thread::available_parallelism()
        .map(|p| p.get())
        .unwrap_or(4)
}

/// Handle for sending work to the pool
#[derive(Clone)]
pub struct WorkerPoolHandle {
    work_tx: mpsc::Sender<(WorkerRequest, mpsc::Sender<WorkerResponse>)>,
}

impl WorkerPoolHandle {
    /// Send a request and get a receiver for responses
    pub async fn send(
        &self,
        request: WorkerRequest,
    ) -> Result<mpsc::Receiver<WorkerResponse>, IpcError> {
        let (response_tx, response_rx) = mpsc::channel(64);
        self.work_tx
            .send((request, response_tx))
            .await
            .map_err(|_| IpcError::ChannelClosed)?;
        Ok(response_rx)
    }
}

/// Worker pool for processing generation requests
pub struct WorkerPool {
    config: WorkerPoolConfig,
    work_rx: mpsc::Receiver<(WorkerRequest, mpsc::Sender<WorkerResponse>)>,
}

impl WorkerPool {
    /// Create a new worker pool
    pub fn new(config: WorkerPoolConfig) -> (Self, WorkerPoolHandle) {
        let (work_tx, work_rx) = mpsc::channel(config.channel_buffer);

        let handle = WorkerPoolHandle { work_tx };
        let pool = Self { config, work_rx };

        (pool, handle)
    }

    /// Start the worker pool
    pub async fn run(mut self, profiles: Arc<simllm_core::config::Config>) {
        info!(
            "Starting worker pool with {} workers",
            self.config.num_workers
        );

        while let Some((request, response_tx)) = self.work_rx.recv().await {
            let profiles = Arc::clone(&profiles);

            // Spawn a task to handle this request
            tokio::spawn(async move {
                match request {
                    WorkerRequest::GenerateComplete {
                        request_id,
                        profile_name,
                        bot_type,
                        input_tokens,
                        output_tokens,
                        current_rps,
                        seed,
                    } => {
                        // Find profile
                        let profile = profiles
                            .profiles
                            .iter()
                            .find(|p| p.name == profile_name)
                            .cloned();

                        if let Some(profile) = profile {
                            let bot = profiles.bots.iter().find(|b| b.name == bot_type);

                            let mut generator = simllm_generator::TokenStreamGenerator::new(
                                seed,
                                profile,
                                current_rps,
                            );

                            // Check preflight errors
                            if let Some(err) = generator.check_preflight_error(bot) {
                                let error_type = match err {
                                    simllm_generator::GeneratorError::RateLimit => {
                                        WorkerErrorType::RateLimit
                                    }
                                    simllm_generator::GeneratorError::ServerError => {
                                        WorkerErrorType::ServerError
                                    }
                                    simllm_generator::GeneratorError::Refusal => {
                                        WorkerErrorType::Refusal
                                    }
                                    _ => WorkerErrorType::ServerError,
                                };
                                let _ = response_tx
                                    .send(WorkerResponse::Error {
                                        request_id,
                                        error_type,
                                        message: err.to_string(),
                                    })
                                    .await;
                                return;
                            }

                            match generator.generate_complete(output_tokens, bot).await {
                                Ok((content, ttft_ms, itl_ms_avg)) => {
                                    let _ = response_tx
                                        .send(WorkerResponse::Complete {
                                            request_id,
                                            content,
                                            ttft_ms,
                                            itl_ms_avg,
                                            total_tokens: input_tokens + output_tokens,
                                        })
                                        .await;
                                }
                                Err(e) => {
                                    let error_type = match e {
                                        simllm_generator::GeneratorError::Timeout => {
                                            WorkerErrorType::Timeout
                                        }
                                        _ => WorkerErrorType::ServerError,
                                    };
                                    let _ = response_tx
                                        .send(WorkerResponse::Error {
                                            request_id,
                                            error_type,
                                            message: e.to_string(),
                                        })
                                        .await;
                                }
                            }
                        } else {
                            let _ = response_tx
                                .send(WorkerResponse::Error {
                                    request_id,
                                    error_type: WorkerErrorType::ServerError,
                                    message: format!("Profile '{}' not found", profile_name),
                                })
                                .await;
                        }
                    }
                    WorkerRequest::GenerateStream {
                        request_id,
                        profile_name,
                        bot_type,
                        input_tokens: _,
                        output_tokens,
                        current_rps,
                        seed,
                    } => {
                        let profile = profiles
                            .profiles
                            .iter()
                            .find(|p| p.name == profile_name)
                            .cloned();

                        if let Some(profile) = profile {
                            let bot = profiles.bots.iter().find(|b| b.name == bot_type);

                            let mut generator = simllm_generator::TokenStreamGenerator::new(
                                seed,
                                profile.clone(),
                                current_rps,
                            );

                            // Check preflight errors
                            if let Some(err) = generator.check_preflight_error(bot) {
                                let error_type = match err {
                                    simllm_generator::GeneratorError::RateLimit => {
                                        WorkerErrorType::RateLimit
                                    }
                                    simllm_generator::GeneratorError::ServerError => {
                                        WorkerErrorType::ServerError
                                    }
                                    simllm_generator::GeneratorError::Refusal => {
                                        WorkerErrorType::Refusal
                                    }
                                    _ => WorkerErrorType::ServerError,
                                };
                                let _ = response_tx
                                    .send(WorkerResponse::Error {
                                        request_id,
                                        error_type,
                                        message: err.to_string(),
                                    })
                                    .await;
                                return;
                            }

                            let generator = simllm_generator::TokenStreamGenerator::new(
                                seed,
                                profile,
                                current_rps,
                            );
                            let model = profile_name.clone();
                            let stream =
                                generator.generate_stream(request_id.clone(), model, output_tokens);
                            let mut stream = pin!(stream);

                            while let Some(result) = stream.next().await {
                                match result {
                                    Ok(chunk) => {
                                        let _ = response_tx
                                            .send(WorkerResponse::TokenChunk {
                                                request_id: request_id.clone(),
                                                content: chunk.content,
                                                is_first: chunk.is_first,
                                                is_final: chunk.is_final,
                                                finish_reason: chunk.finish_reason,
                                            })
                                            .await;
                                    }
                                    Err(simllm_generator::GeneratorError::StreamAborted {
                                        tokens_sent,
                                    }) => {
                                        let _ = response_tx
                                            .send(WorkerResponse::StreamAborted {
                                                request_id: request_id.clone(),
                                                tokens_sent,
                                            })
                                            .await;
                                        break;
                                    }
                                    Err(e) => {
                                        let error_type = match e {
                                            simllm_generator::GeneratorError::Timeout => {
                                                WorkerErrorType::Timeout
                                            }
                                            _ => WorkerErrorType::ServerError,
                                        };
                                        let _ = response_tx
                                            .send(WorkerResponse::Error {
                                                request_id: request_id.clone(),
                                                error_type,
                                                message: e.to_string(),
                                            })
                                            .await;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    WorkerRequest::Shutdown => {
                        info!("Worker received shutdown signal");
                    }
                }
            });
        }

        info!("Worker pool shutting down");
    }
}
