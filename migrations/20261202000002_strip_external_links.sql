-- Strip ALL external website URLs and bare domain links from already-synced products
-- while keeping @kim12ad and real customer emails intact.

UPDATE partner_products
SET
    name = btrim(
        regexp_replace(
            regexp_replace(
                regexp_replace(
                    replace(name, 'https://t.me/kim12ad', '@kim12ad'),
                    'https?://[^\s<>)"'']+',
                    '',
                    'gi'
                ),
                '(^|[^A-Za-z0-9@._%+-])www\.[^\s<>)"'']+',
                '\1',
                'gi'
            ),
            '(^|[^A-Za-z0-9@._%+-])([A-Za-z0-9-]+\.)+(com|net|org|io|vn|online|me|gg|be|ly|ai|app|site|xyz|pro|co|shop|store|top|vip|cc|tv|info|dev|club|link|click|so|xin|now|id)(/[A-Za-z0-9_./?=&%#~+-]*)?',
            '\1',
            'gi'
        )
    ),
    description = btrim(
        regexp_replace(
            regexp_replace(
                regexp_replace(
                    replace(description, 'https://t.me/kim12ad', '@kim12ad'),
                    'https?://[^\s<>)"'']+',
                    '',
                    'gi'
                ),
                '(^|[^A-Za-z0-9@._%+-])www\.[^\s<>)"'']+',
                '\1',
                'gi'
            ),
            '(^|[^A-Za-z0-9@._%+-])([A-Za-z0-9-]+\.)+(com|net|org|io|vn|online|me|gg|be|ly|ai|app|site|xyz|pro|co|shop|store|top|vip|cc|tv|info|dev|club|link|click|so|xin|now|id)(/[A-Za-z0-9_./?=&%#~+-]*)?',
            '\1',
            'gi'
        )
    ),
    maintenance_note = btrim(
        regexp_replace(
            regexp_replace(
                regexp_replace(
                    replace(maintenance_note, 'https://t.me/kim12ad', '@kim12ad'),
                    'https?://[^\s<>)"'']+',
                    '',
                    'gi'
                ),
                '(^|[^A-Za-z0-9@._%+-])www\.[^\s<>)"'']+',
                '\1',
                'gi'
            ),
            '(^|[^A-Za-z0-9@._%+-])([A-Za-z0-9-]+\.)+(com|net|org|io|vn|online|me|gg|be|ly|ai|app|site|xyz|pro|co|shop|store|top|vip|cc|tv|info|dev|club|link|click|so|xin|now|id)(/[A-Za-z0-9_./?=&%#~+-]*)?',
            '\1',
            'gi'
        )
    ),
    updated_at = NOW();

UPDATE gemini_plans
SET
    name = btrim(
        regexp_replace(
            regexp_replace(
                regexp_replace(
                    replace(name, 'https://t.me/kim12ad', '@kim12ad'),
                    'https?://[^\s<>)"'']+',
                    '',
                    'gi'
                ),
                '(^|[^A-Za-z0-9@._%+-])www\.[^\s<>)"'']+',
                '\1',
                'gi'
            ),
            '(^|[^A-Za-z0-9@._%+-])([A-Za-z0-9-]+\.)+(com|net|org|io|vn|online|me|gg|be|ly|ai|app|site|xyz|pro|co|shop|store|top|vip|cc|tv|info|dev|club|link|click|so|xin|now|id)(/[A-Za-z0-9_./?=&%#~+-]*)?',
            '\1',
            'gi'
        )
    ),
    description_note = btrim(
        regexp_replace(
            regexp_replace(
                regexp_replace(
                    replace(description_note, 'https://t.me/kim12ad', '@kim12ad'),
                    'https?://[^\s<>)"'']+',
                    '',
                    'gi'
                ),
                '(^|[^A-Za-z0-9@._%+-])www\.[^\s<>)"'']+',
                '\1',
                'gi'
            ),
            '(^|[^A-Za-z0-9@._%+-])([A-Za-z0-9-]+\.)+(com|net|org|io|vn|online|me|gg|be|ly|ai|app|site|xyz|pro|co|shop|store|top|vip|cc|tv|info|dev|club|link|click|so|xin|now|id)(/[A-Za-z0-9_./?=&%#~+-]*)?',
            '\1',
            'gi'
        )
    ),
    maintenance_note = btrim(
        regexp_replace(
            regexp_replace(
                regexp_replace(
                    replace(maintenance_note, 'https://t.me/kim12ad', '@kim12ad'),
                    'https?://[^\s<>)"'']+',
                    '',
                    'gi'
                ),
                '(^|[^A-Za-z0-9@._%+-])www\.[^\s<>)"'']+',
                '\1',
                'gi'
            ),
            '(^|[^A-Za-z0-9@._%+-])([A-Za-z0-9-]+\.)+(com|net|org|io|vn|online|me|gg|be|ly|ai|app|site|xyz|pro|co|shop|store|top|vip|cc|tv|info|dev|club|link|click|so|xin|now|id)(/[A-Za-z0-9_./?=&%#~+-]*)?',
            '\1',
            'gi'
        )
    ),
    updated_at = NOW();
