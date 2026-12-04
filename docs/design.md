# 工作原理

本节介绍 `bili-sync` 的领域结构和媒体库映射。具体实现以代码和测试为准。

## b 站的视频结构

- 收藏夹、稍后再看、视频合集、视频列表等结构都是由一系列视频构成的列表；
- 每个视频都有唯一的 bvid，包含封面、描述、标签，以及一个或多个分页；
- 每个分页都有唯一的 cid，包含封面、视频、音频和弹幕。

后文将收藏夹、稍后再看这类结构统称为 video source，将视频称为 video，
将分页称为 page：**video source 包含若干 video，video 包含若干 page**。

视频合集/视频列表与多页视频容易混淆：

+ **视频合集是由多个仅包含单个 page 的 video 组成的 video source**；

+ **多页视频是由多个 page 组成的 video**。

两者处于不同层级，因此程序的处理方式不同。

## 与 EMBY 媒体库的对应关系

EMBY 的一般结构是：`媒体库 - 文件夹 - 电影/电视剧 - 分季/分集`。本项目的对应关系为：

1. **文件夹**：对应 b 站的 video source；
2. **电视剧**：对应 b 站的 video；
3. **第一季的所有分集**：对应 b 站的 page。

当 video 仅有一个 page 时，程序将 page 展开到第二层级，使其成为与电视剧同级的电影。

因此，**需要将媒体库类型设置为“混合内容”**，才能在同一媒体库中同时显示电视剧与电影。

### 单 page 的 video

![single_page](./assets/single_page.webp)

### 多 page 的 video

![multi_page](./assets/multi_page.webp)

![multi_page_detail](./assets/multi_page_detail.webp)

## 实现入口

表结构、字段约束、删除/失效语义和同步流程以
[`bili_sync_entity`](https://github.com/nothingness0db/bili-eye/tree/main/crates/bili_sync_entity/src/entities)
与 [`workflow.rs`](https://github.com/nothingness0db/bili-eye/blob/main/crates/bili_sync/src/workflow.rs)
为准。本页只保留领域层级和媒体库映射，避免重复维护实现细节。
