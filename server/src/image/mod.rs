//! 图像配准与自动区块提取（技术文档 §4.2）。
//! 纯 Rust 实现（§12 备选）：零系统依赖，CI 无需安装 OpenCV。

pub mod corners;
pub mod homography;
pub mod pipeline;
pub mod preprocess;
