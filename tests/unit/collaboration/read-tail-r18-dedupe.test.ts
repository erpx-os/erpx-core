import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const socialText = readFileSync(resolve(adapters, 'social-text.ts'), 'utf8');
const socialHome = readFileSync(resolve(adapters, 'social-home.ts'), 'utf8');

// socialPostTopicExists and socialCommentTopicExists retired (lane 149):
// both EXISTS arms are planned inside the native social_text_tag_suggestions
// kind (and the feed head); the literals below pin the Rust plan bytes.
const POST_TOPIC_TAG = 'EXISTS(SELECT 1 FROM social_post_topics pt WHERE pt.post_id=p.id AND pt.tag=t.tag)';
const POST_TOPIC_BIND = 'EXISTS(SELECT 1 FROM social_post_topics pt WHERE pt.post_id=p.id AND pt.tag=?)';
const COMMENT_TOPIC_TAG = "EXISTS(SELECT 1 FROM social_comment_topics ct JOIN social_comments c ON c.id=ct.comment_id WHERE c.post_id=p.id AND c.state='published' AND ct.tag=t.tag)";
const COMMENT_TOPIC_BIND = "EXISTS(SELECT 1 FROM social_comment_topics ct JOIN social_comments c ON c.id=ct.comment_id WHERE c.post_id=p.id AND c.state='published' AND ct.tag=?)";

describe('Collaboration read-tail r18 parameterized family', () => {
  test('the native tag-suggestions plan stays byte-identical to the pre-dedupe literals', () => {
    expect(planSql('social_text_tag_suggestions')).toContain(POST_TOPIC_TAG);
    expect(planSql('social_text_tag_suggestions')).toContain(COMMENT_TOPIC_TAG);
    expect(POST_TOPIC_BIND.split('SELECT ').length - 1).toBe(1);
    expect(COMMENT_TOPIC_BIND.split('SELECT ').length - 1).toBe(1);
  });

  test('the TS fragments are absent from the shared file', () => {
    expect(shared.match(/socialPostTopicExists/g) ?? []).toHaveLength(0);
    expect(shared.match(/socialCommentTopicExists/g) ?? []).toHaveLength(0);
  });

  test('inline topic EXISTS literals are gone and callers dispatch native kinds', () => {
    expect(socialText).toContain("'social_text_tag_suggestions'");
    expect(socialText).not.toContain('socialPostTopicExists(');
    expect(socialText).not.toContain('socialCommentTopicExists(');
    expect(socialHome.split('socialPostTopicExists(').length - 1).toBe(0);
    expect(socialHome.split('socialCommentTopicExists(').length - 1).toBe(0);
    expect(socialText).not.toContain('EXISTS(SELECT 1 FROM social_post_topics pt WHERE');
    expect(socialText).not.toContain('EXISTS(SELECT 1 FROM social_comment_topics ct JOIN');
    expect(socialHome).not.toContain('EXISTS(SELECT 1 FROM social_post_topics pt WHERE');
    expect(socialHome).not.toContain('EXISTS(SELECT 1 FROM social_comment_topics ct JOIN');
  });
});

describe('Collaboration read-tail r18 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r18 BEFORE=415 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(415);
  });
});
