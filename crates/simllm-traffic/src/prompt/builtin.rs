//! Built-in prompt sets.

use super::{PromptCategory, PromptDefaults, PromptTemplate};

/// Coding-related prompts
pub fn coding_prompts() -> PromptCategory {
    PromptCategory {
        name: "coding".to_string(),
        description: Some("Code generation, debugging, and development tasks".to_string()),
        defaults: PromptDefaults {
            max_tokens: Some(1000),
            temperature: Some(0.3),
            stream: Some(true),
        },
        prompts: vec![
            PromptTemplate {
                id: "write_function".to_string(),
                system: Some("You are an expert programmer. Write clean, efficient code.".to_string()),
                user: "Write a function that calculates the factorial of a number in Python.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "debug_code".to_string(),
                system: Some("You are a debugging expert. Analyze code and find bugs.".to_string()),
                user: "Debug this Python code that should reverse a string but returns None:\n```python\ndef reverse(s):\n    s[::-1]\n```".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "explain_code".to_string(),
                system: Some("You are a patient teacher explaining code concepts.".to_string()),
                user: "Explain how recursion works with a simple example.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "optimize_code".to_string(),
                system: Some("You are a performance optimization expert.".to_string()),
                user: "How can I optimize this nested loop that finds duplicates in a list?".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "write_test".to_string(),
                system: Some("You are a testing expert. Write comprehensive tests.".to_string()),
                user: "Write unit tests for a function that validates email addresses.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "api_design".to_string(),
                system: Some("You are an API design expert.".to_string()),
                user: "Design a REST API for a todo list application.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "refactor".to_string(),
                system: Some("You are a code quality expert.".to_string()),
                user: "Refactor this code to follow SOLID principles.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "sql_query".to_string(),
                system: Some("You are a database expert.".to_string()),
                user: "Write a SQL query to find the top 10 customers by total order value.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
        ],
    }
}

/// Writing-related prompts
pub fn writing_prompts() -> PromptCategory {
    PromptCategory {
        name: "writing".to_string(),
        description: Some("Creative writing, emails, and documentation tasks".to_string()),
        defaults: PromptDefaults {
            max_tokens: Some(500),
            temperature: Some(0.7),
            stream: Some(true),
        },
        prompts: vec![
            PromptTemplate {
                id: "email_professional".to_string(),
                system: Some("You are a professional communication expert.".to_string()),
                user: "Write a professional email requesting a meeting with a potential client."
                    .to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "blog_intro".to_string(),
                system: Some("You are a content writer.".to_string()),
                user: "Write an engaging introduction for a blog post about machine learning."
                    .to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "product_description".to_string(),
                system: Some("You are a marketing copywriter.".to_string()),
                user: "Write a compelling product description for a smart water bottle."
                    .to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "story_short".to_string(),
                system: Some("You are a creative fiction writer.".to_string()),
                user: "Write a short story about a robot learning to paint.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "documentation".to_string(),
                system: Some("You are a technical writer.".to_string()),
                user: "Write documentation for a REST API endpoint that creates a new user."
                    .to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "social_post".to_string(),
                system: Some("You are a social media manager.".to_string()),
                user: "Write an engaging LinkedIn post about productivity tips.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
        ],
    }
}

/// Q&A-related prompts
pub fn qa_prompts() -> PromptCategory {
    PromptCategory {
        name: "qa".to_string(),
        description: Some("Question answering and explanations".to_string()),
        defaults: PromptDefaults {
            max_tokens: Some(300),
            temperature: Some(0.5),
            stream: Some(true),
        },
        prompts: vec![
            PromptTemplate {
                id: "explain_concept".to_string(),
                system: Some("You are a knowledgeable assistant.".to_string()),
                user: "Explain quantum computing in simple terms.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "compare".to_string(),
                system: Some("You are an analytical assistant.".to_string()),
                user: "Compare and contrast TCP and UDP protocols.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "how_to".to_string(),
                system: Some("You are a helpful guide.".to_string()),
                user: "How do I set up a Python virtual environment?".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "definition".to_string(),
                system: Some("You are an encyclopedia.".to_string()),
                user: "What is the difference between a compiler and an interpreter?".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "troubleshoot".to_string(),
                system: Some("You are a troubleshooting expert.".to_string()),
                user: "Why might a website load slowly?".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "best_practice".to_string(),
                system: Some("You are a best practices advisor.".to_string()),
                user: "What are the best practices for password security?".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "pros_cons".to_string(),
                system: Some("You are an objective analyst.".to_string()),
                user: "What are the pros and cons of microservices architecture?".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
        ],
    }
}

/// Analysis-related prompts
pub fn analysis_prompts() -> PromptCategory {
    PromptCategory {
        name: "analysis".to_string(),
        description: Some("Data analysis and summarization tasks".to_string()),
        defaults: PromptDefaults {
            max_tokens: Some(600),
            temperature: Some(0.4),
            stream: Some(true),
        },
        prompts: vec![
            PromptTemplate {
                id: "summarize".to_string(),
                system: Some("You are a summarization expert.".to_string()),
                user: "Summarize the key points of agile methodology.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "analyze_trend".to_string(),
                system: Some("You are a trend analyst.".to_string()),
                user: "Analyze the trend of remote work adoption in tech companies.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "evaluate".to_string(),
                system: Some("You are a critical evaluator.".to_string()),
                user: "Evaluate the effectiveness of test-driven development.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "identify_issues".to_string(),
                system: Some("You are a problem analyst.".to_string()),
                user: "Identify potential issues in a monolithic architecture.".to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
            PromptTemplate {
                id: "recommend".to_string(),
                system: Some("You are a technology advisor.".to_string()),
                user: "Recommend a database solution for a high-traffic e-commerce site."
                    .to_string(),
                variables: vec![],
                expected_output_tokens: None,
                follow_ups: vec![],
                weight: 1.0,
            },
        ],
    }
}
