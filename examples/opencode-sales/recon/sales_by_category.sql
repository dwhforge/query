-- Расчёт продаж по категориям + сверка кодов (SKU) продаж со справочником товаров.
-- Вход: ../sales.csv, ../products.csv
-- Запуск: duckdb -c ".read sales_by_category.sql"   (из этой папки)
-- Принцип: никакие соответствия не выводятся эвристически — только точное равенство sku.

CREATE OR REPLACE TABLE sales_raw AS
SELECT * FROM read_csv_auto('../sales.csv', header = true);

CREATE OR REPLACE TABLE products_raw AS
SELECT * FROM read_csv_auto('../products.csv', header = true);

-- Контроль входных данных: дубликаты кода в справочнике (ломают join 1:N)
.mode column
SELECT 'sales rows' AS check, COUNT(*) AS n, COUNT(DISTINCT sale_id) AS distinct_keys FROM sales_raw
UNION ALL
SELECT 'product rows', COUNT(*), COUNT(DISTINCT sku) FROM products_raw;

-- 1) Продажи, код которых есть в справочнике (только точное совпадение, trim + регистр как есть)
CREATE OR REPLACE TABLE sales_matched AS
SELECT s.*, p.product_name, p.category
FROM sales_raw s
JOIN products_raw p USING (sku);

-- 2) Продажи с кодом, отсутствующим в справочнике (потенциально «теряющиеся»)
CREATE OR REPLACE TABLE sales_unmatched AS
SELECT *
FROM sales_raw s
WHERE NOT EXISTS (SELECT 1 FROM products_raw p WHERE p.sku = s.sku);

-- Расчёт по категориям (только сопоставленные строки)
.mode column
.headers on
SELECT
    category,
    COUNT(DISTINCT sale_id)      AS sales_cnt,
    SUM(units)                   AS units,
    ROUND(SUM(amount), 2)        AS amount
FROM sales_matched
GROUP BY category
ORDER BY amount DESC;

-- Итоговая сверка: сколько денег/штук попало в расчёт и сколько не попало
.mode column
SELECT
    COUNT(*)                     AS rows_total,
    COUNT(DISTINCT sale_id)      AS sales_total,
    ROUND(SUM(amount), 2)        AS amount_total
FROM sales_raw;

SELECT
    COUNT(*)                     AS rows_matched,
    ROUND(SUM(amount), 2)        AS amount_matched
FROM sales_matched;

SELECT
    sale_id, sku, units, amount, sale_date
FROM sales_unmatched
ORDER BY sale_id;

-- Диагностика возможных причин расхождения (только факты, без вывода соответствий):
-- коды справочника, чей числовой суффикс совпадает с суффиксом нераспознанного кода.
-- Это ПРЕДПОЛОЖЕНИЕ для ручной проверки, в расчёт не включается.
.mode column
SELECT u.sku AS unmatched_sku, u.sale_id, p.sku AS product_sku_with_same_suffix
FROM sales_unmatched u
JOIN products_raw p
  ON regexp_replace(p.sku, '^\D+', '') = regexp_replace(u.sku, '^\D+', '')
WHERE regexp_replace(p.sku, '^\D+', '') <> '';

-- Экспорт результатов (воспроизводимый артефакт)
COPY (
    SELECT category, COUNT(DISTINCT sale_id) AS sales_cnt, SUM(units) AS units,
           ROUND(SUM(amount), 2) AS amount
    FROM sales_matched GROUP BY category ORDER BY amount DESC
) TO 'sales_by_category.csv' (HEADER, DELIMITER ',');

COPY (
    SELECT sale_id, sku, units, amount, sale_date,
           'sku not found in products.csv' AS exclusion_reason
    FROM sales_unmatched ORDER BY sale_id
) TO 'unmatched_sales.csv' (HEADER, DELIMITER ',');
